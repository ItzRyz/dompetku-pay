use app::jobs::send_webhook::SendWebhook;
use app::models::User;
use app::services::webhook;
use laravel::db;
use laravel::testing::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const SECRET: &str = "whsec_test_secret";

/// Serves one request with `status`, returns the raw request text.
async fn one_shot_server(status: u16) -> (String, tokio::task::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/hook", listener.local_addr().unwrap());
    let handle = tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.unwrap();
        let mut buf = vec![0u8; 8192];
        let n = sock.read(&mut buf).await.unwrap();
        let reply = format!("HTTP/1.1 {status} X\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
        sock.write_all(reply.as_bytes()).await.unwrap();
        String::from_utf8_lossy(&buf[..n]).into_owned()
    });
    (url, handle)
}

async fn delivery(webhook_url: Option<&str>) -> laravel::Result<i64> {
    let user = User::factory().create().await?;
    let uid = user.id as i64;
    let merchant_id = db::query!(
        "INSERT INTO merchants (user_id, name, api_key_hash, webhook_url, webhook_secret, created_at, updated_at)
         VALUES ({uid}, 'Toko', md5(random()::text), {webhook_url}, {SECRET}, now(), now()) RETURNING id"
    )
    .insert_returning_id()
    .await?
    .expect("merchant");
    let invoice_id = db::query!(
        "INSERT INTO invoices (merchant_id, external_id, amount, status, expires_at, created_at, updated_at)
         VALUES ({merchant_id}, 'ORDER-1', 25000, 'paid', now() + interval '1 hour', now(), now()) RETURNING id::text"
    )
    .scalar::<String>()
    .await?
    .expect("invoice");
    let payload = r#"{"event":"invoice.paid","external_id":"ORDER-1","amount":25000}"#;
    Ok(db::query!(
        "INSERT INTO webhook_deliveries (invoice_id, payload, created_at, updated_at)
         VALUES ({invoice_id}::uuid, {payload}::text::json, now(), now()) RETURNING id"
    )
    .insert_returning_id()
    .await?
    .expect("delivery"))
}

fn header<'a>(req: &'a str, name: &str) -> &'a str {
    req.lines()
        .find_map(|l| {
            l.to_ascii_lowercase()
                .starts_with(&format!("{name}:"))
                .then(|| l.split_once(':').unwrap().1.trim())
        })
        .unwrap_or_else(|| panic!("missing header {name} in:\n{req}"))
}

#[laravel::test]
async fn delivers_a_signed_payload_and_marks_it_delivered(app: Application) -> laravel::Result<()> {
    let (url, server) = one_shot_server(200).await;
    let id = delivery(Some(&url)).await?;

    app.job(SendWebhook { delivery_id: id }).await.assert_succeeded();

    let req = server.await.unwrap();
    let body = req.split("\r\n\r\n").nth(1).unwrap();
    let ts: i64 = header(&req, "x-dompetku-timestamp").parse().unwrap();
    assert_eq!(header(&req, "x-dompetku-signature"), webhook::sign(SECRET, ts, body));

    let row = db::query!(
        "SELECT attempts, last_status_code, delivered_at IS NOT NULL AS done FROM webhook_deliveries WHERE id = {id}"
    )
    .select_one()
    .await?
    .unwrap();
    assert_eq!(row.try_get::<i32>("attempts")?, 1);
    assert_eq!(row.try_get::<i32>("last_status_code")?, 200);
    assert!(row.try_get::<bool>("done")?);
    Ok(())
}

#[laravel::test]
async fn a_failing_endpoint_fails_the_attempt_and_records_it(app: Application) -> laravel::Result<()> {
    let (url, _server) = one_shot_server(500).await;
    let id = delivery(Some(&url)).await?;

    app.job(SendWebhook { delivery_id: id }).await.assert_failed();

    let row = db::query!(
        "SELECT attempts, last_status_code, delivered_at IS NOT NULL AS done FROM webhook_deliveries WHERE id = {id}"
    )
    .select_one()
    .await?
    .unwrap();
    assert_eq!(row.try_get::<i32>("attempts")?, 1);
    assert_eq!(row.try_get::<i32>("last_status_code")?, 500);
    assert!(!row.try_get::<bool>("done")?);
    Ok(())
}

#[laravel::test]
async fn an_unreachable_endpoint_is_retried_not_lost(app: Application) -> laravel::Result<()> {
    let id = delivery(Some("http://127.0.0.1:9/hook")).await?;
    app.job(SendWebhook { delivery_id: id }).await.assert_failed();
    let code = db::query!("SELECT last_status_code FROM webhook_deliveries WHERE id = {id}")
        .scalar::<i32>()
        .await?;
    assert_eq!(code, Some(0));
    Ok(())
}

#[laravel::test]
async fn merchants_without_a_webhook_url_are_skipped(app: Application) -> laravel::Result<()> {
    let id = delivery(None).await?;
    app.job(SendWebhook { delivery_id: id }).await.assert_succeeded();
    Ok(())
}
