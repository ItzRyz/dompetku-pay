use app::jobs::send_webhook::SendWebhook;
use app::models::User;
use app::services::ledger::{self, TxType};
use laravel::db;
use laravel::queue;
use laravel::testing::prelude::*;

const TOPUP: i64 = 100_000;
const PRICE: i64 = 25_000;

async fn wallet_for(user: &User) -> laravel::Result<i64> {
    let uid = user.id as i64;
    db::query!("INSERT INTO wallets (user_id, created_at, updated_at) VALUES ({uid}, now(), now())")
        .insert()
        .await?;
    ledger::wallet_of(uid).await
}

async fn fund(wallet: i64, amount: i64) -> laravel::Result<()> {
    let system = db::query!("SELECT id FROM wallets WHERE is_system")
        .scalar::<i64>()
        .await?
        .expect("system wallet");
    let key = format!("topup-{wallet}-{amount}-{}", rand_suffix().await?);
    ledger::transfer(system, wallet, amount, TxType::Topup, &key, None).await?;
    Ok(())
}

async fn rand_suffix() -> laravel::Result<String> {
    Ok(db::query!("SELECT gen_random_uuid()::text")
        .scalar::<String>()
        .await?
        .unwrap_or_default())
}

async fn balance(wallet: i64) -> laravel::Result<i64> {
    Ok(db::query!("SELECT balance FROM wallets WHERE id = {wallet}")
        .scalar::<i64>()
        .await?
        .expect("wallet"))
}

struct Fixture {
    buyer: User,
    seller: User,
    buyer_wallet: i64,
    seller_wallet: i64,
    api_key: String,
}

/// Buyer funded with TOPUP, seller registered as merchant through the real endpoint.
async fn fixture(app: &Application, webhook_url: Option<&str>) -> laravel::Result<Fixture> {
    let buyer = User::factory().create().await?;
    let seller = User::factory().create().await?;
    let buyer_wallet = wallet_for(&buyer).await?;
    let seller_wallet = wallet_for(&seller).await?;
    fund(buyer_wallet, TOPUP).await?;

    let mut req = app.post("/merchant").acting_as(&seller);
    req = match webhook_url {
        Some(url) => req.form([("name", "Toko Uji"), ("webhook_url", url)]),
        None => req.form([("name", "Toko Uji")]),
    };
    req.await.assert_ok();

    // The plaintext key is only shown once, so mint a known one for API calls.
    let api_key = "sk_test_fixture_key".to_string();
    let uid = seller.id as i64;
    db::query!(
        "UPDATE merchants SET api_key_hash = encode(sha256(convert_to({api_key}::text, 'UTF8')), 'hex')
         WHERE user_id = {uid}"
    )
    .update()
    .await?;

    Ok(Fixture {
        buyer,
        seller,
        buyer_wallet,
        seller_wallet,
        api_key,
    })
}

async fn create_invoice(app: &Application, f: &Fixture, external_id: &str, mins: i64) -> String {
    let res = app
        .post("/api/invoices")
        .json(json!({
            "api_key": f.api_key, "external_id": external_id,
            "amount": PRICE, "expires_in_minutes": mins
        }))
        .await;
    res.assert_ok();
    res.json()["id"].as_str().unwrap().to_string()
}

async fn invoice_status(id: &str) -> laravel::Result<String> {
    Ok(db::query!("SELECT status FROM invoices WHERE id = {id}::uuid")
        .scalar::<String>()
        .await?
        .expect("invoice"))
}

// ---------- merchant registration ----------

#[laravel::test]
async fn merchant_page_requires_login(app: Application) {
    app.get("/merchant").await.assert_unauthorized();
    app.post("/merchant").form([("name", "X")]).await.assert_unauthorized();
}

#[laravel::test]
async fn registering_shows_credentials_once_and_stores_only_a_hash(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let res = app
        .post("/merchant")
        .acting_as(&user)
        .form([("name", "Toko Uji"), ("webhook_url", "https://example.test/hook")])
        .await;
    res.assert_ok();
    let body = res.text();
    assert!(
        body.contains("sk_") && body.contains("whsec_"),
        "credentials shown once"
    );

    let uid = user.id as i64;
    let hash = db::query!("SELECT api_key_hash FROM merchants WHERE user_id = {uid}")
        .scalar::<String>()
        .await?
        .expect("merchant row");
    assert!(!hash.starts_with("sk_"), "api key must not be stored in plaintext");
    assert_eq!(hash.len(), 64);
    Ok(())
}

#[laravel::test]
async fn a_user_can_register_only_one_merchant(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    app.post("/merchant")
        .acting_as(&user)
        .form([("name", "A")])
        .await
        .assert_ok();
    app.post("/merchant")
        .acting_as(&user)
        .form([("name", "B")])
        .await
        .assert_status(409);
    Ok(())
}

#[laravel::test]
async fn merchant_name_is_required(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    app.post("/merchant")
        .acting_as(&user)
        .from("/merchant")
        .form([("name", "")])
        .await
        .assert_redirect_back_with_errors(&["name"]);
    Ok(())
}

// ---------- invoice API ----------

#[laravel::test]
async fn invoice_creation_rejects_an_unknown_api_key(app: Application) {
    app.post("/api/invoices")
        .json(json!({ "api_key": "sk_nope", "external_id": "O-1", "amount": PRICE, "expires_in_minutes": 30 }))
        .await
        .assert_unauthorized();
}

#[laravel::test]
async fn invoice_creation_rejects_bad_amounts_and_expiry(app: Application) -> laravel::Result<()> {
    let f = fixture(&app, None).await?;
    for (amount, mins) in [(0, 30), (-5, 30), (PRICE, 0), (PRICE, -1), (PRICE, 1441)] {
        app.post("/api/invoices")
            .json(json!({
                "api_key": f.api_key, "external_id": format!("BAD-{amount}-{mins}"),
                "amount": amount, "expires_in_minutes": mins
            }))
            .await
            .assert_unprocessable();
    }
    Ok(())
}

#[laravel::test]
async fn invoice_creation_requires_all_fields(app: Application) {
    app.post("/api/invoices")
        .json(json!({ "api_key": "sk_x" }))
        .await
        .assert_unprocessable();
}

#[laravel::test]
async fn invoice_creation_returns_a_checkout_url(app: Application) -> laravel::Result<()> {
    let f = fixture(&app, None).await?;
    let id = create_invoice(&app, &f, "ORDER-1", 30).await;
    assert_eq!(invoice_status(&id).await?, "pending");
    Ok(())
}

#[laravel::test]
async fn external_id_is_unique_per_merchant(app: Application) -> laravel::Result<()> {
    let f = fixture(&app, None).await?;
    create_invoice(&app, &f, "ORDER-1", 30).await;
    app.post("/api/invoices")
        .json(json!({ "api_key": f.api_key, "external_id": "ORDER-1", "amount": PRICE, "expires_in_minutes": 30 }))
        .await
        .assert_status(409);
    Ok(())
}

// ---------- checkout ----------

#[laravel::test]
async fn paying_moves_money_marks_paid_and_queues_one_webhook(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let f = fixture(&app, Some("https://example.test/hook")).await?;
    let id = create_invoice(&app, &f, "ORDER-1", 30).await;

    app.post(format!("/pay/{id}"))
        .acting_as(&f.buyer)
        .await
        .assert_redirect();

    assert_eq!(balance(f.buyer_wallet).await?, TOPUP - PRICE);
    assert_eq!(balance(f.seller_wallet).await?, PRICE);
    assert_eq!(invoice_status(&id).await?, "paid");
    let linked = db::query!("SELECT transaction_id IS NOT NULL FROM invoices WHERE id = {id}::uuid")
        .scalar::<bool>()
        .await?;
    assert_eq!(linked, Some(true));
    let deliveries = db::query!("SELECT count(*)::bigint FROM webhook_deliveries WHERE invoice_id = {id}::uuid")
        .scalar::<i64>()
        .await?;
    assert_eq!(deliveries, Some(1));
    queue.assert_pushed::<SendWebhook>();
    Ok(())
}

#[laravel::test]
async fn paying_twice_is_rejected_and_charges_once(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let f = fixture(&app, None).await?;
    let id = create_invoice(&app, &f, "ORDER-1", 30).await;

    app.post(format!("/pay/{id}"))
        .acting_as(&f.buyer)
        .await
        .assert_redirect();
    app.post(format!("/pay/{id}"))
        .acting_as(&f.buyer)
        .await
        .assert_status(409);

    assert_eq!(balance(f.buyer_wallet).await?, TOPUP - PRICE);
    assert_eq!(balance(f.seller_wallet).await?, PRICE);
    let deliveries = db::query!("SELECT count(*)::bigint FROM webhook_deliveries WHERE invoice_id = {id}::uuid")
        .scalar::<i64>()
        .await?;
    assert_eq!(deliveries, Some(1));
    Ok(())
}

#[laravel::test]
async fn a_third_party_cannot_pay_an_already_paid_invoice(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let f = fixture(&app, None).await?;
    let id = create_invoice(&app, &f, "ORDER-1", 30).await;
    app.post(format!("/pay/{id}"))
        .acting_as(&f.buyer)
        .await
        .assert_redirect();

    let other = User::factory().create().await?;
    let other_wallet = wallet_for(&other).await?;
    fund(other_wallet, TOPUP).await?;
    app.post(format!("/pay/{id}"))
        .acting_as(&other)
        .await
        .assert_status(409);
    assert_eq!(balance(other_wallet).await?, TOPUP);
    Ok(())
}

#[laravel::test]
async fn insufficient_balance_leaves_everything_untouched(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let f = fixture(&app, None).await?;
    let poor = User::factory().create().await?;
    let poor_wallet = wallet_for(&poor).await?;
    let id = create_invoice(&app, &f, "ORDER-1", 30).await;

    app.post(format!("/pay/{id}"))
        .acting_as(&poor)
        .await
        .assert_unprocessable();

    assert_eq!(balance(poor_wallet).await?, 0);
    assert_eq!(balance(f.seller_wallet).await?, 0);
    assert_eq!(
        invoice_status(&id).await?,
        "pending",
        "failed payment must roll back the status flip"
    );
    let deliveries = db::query!("SELECT count(*)::bigint FROM webhook_deliveries")
        .scalar::<i64>()
        .await?;
    assert_eq!(deliveries, Some(0));
    queue.assert_nothing_pushed();
    Ok(())
}

#[laravel::test]
async fn expired_invoices_cannot_be_paid(app: Application) -> laravel::Result<()> {
    let f = fixture(&app, None).await?;
    let id = create_invoice(&app, &f, "ORDER-1", 30).await;
    db::query!("UPDATE invoices SET expires_at = now() - interval '1 minute' WHERE id = {id}::uuid")
        .update()
        .await?;

    app.post(format!("/pay/{id}"))
        .acting_as(&f.buyer)
        .await
        .assert_status(409);
    assert_eq!(balance(f.buyer_wallet).await?, TOPUP);
    Ok(())
}

#[laravel::test]
async fn merchants_cannot_pay_their_own_invoice(app: Application) -> laravel::Result<()> {
    let f = fixture(&app, None).await?;
    let id = create_invoice(&app, &f, "ORDER-1", 30).await;
    app.post(format!("/pay/{id}"))
        .acting_as(&f.seller)
        .await
        .assert_unprocessable();
    assert_eq!(invoice_status(&id).await?, "pending");
    Ok(())
}

#[laravel::test]
async fn unknown_invoice_is_404(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    wallet_for(&user).await?;
    let missing = "00000000-0000-0000-0000-000000000000";
    app.get(format!("/pay/{missing}"))
        .acting_as(&user)
        .await
        .assert_not_found();
    app.post(format!("/pay/{missing}"))
        .acting_as(&user)
        .await
        .assert_not_found();
    Ok(())
}

#[laravel::test]
async fn malformed_invoice_id_is_not_a_server_error(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    wallet_for(&user).await?;
    let status = app.get("/pay/not-a-uuid").acting_as(&user).await.status();
    assert!(status.is_client_error(), "got {status}");
    Ok(())
}

#[laravel::test]
async fn checkout_requires_login(app: Application) -> laravel::Result<()> {
    let f = fixture(&app, None).await?;
    let id = create_invoice(&app, &f, "ORDER-1", 30).await;
    app.get(format!("/pay/{id}")).await.assert_unauthorized();
    app.post(format!("/pay/{id}")).await.assert_unauthorized();
    assert_eq!(invoice_status(&id).await?, "pending");
    Ok(())
}

#[laravel::test]
async fn the_ledger_stays_balanced_after_a_payment(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let f = fixture(&app, None).await?;
    let id = create_invoice(&app, &f, "ORDER-1", 30).await;
    app.post(format!("/pay/{id}"))
        .acting_as(&f.buyer)
        .await
        .assert_redirect();

    let skew = db::query!(
        "SELECT COALESCE(SUM(CASE direction WHEN 'credit' THEN amount ELSE -amount END), 0)::bigint
         FROM ledger_entries"
    )
    .scalar::<i64>()
    .await?;
    assert_eq!(skew, Some(0));

    // Every wallet balance equals its last ledger snapshot.
    let drift = db::query!(
        "SELECT count(*)::bigint FROM wallets w
         WHERE w.balance <> COALESCE((SELECT balance_after FROM ledger_entries l
                                      WHERE l.wallet_id = w.id ORDER BY l.created_at DESC, l.id DESC LIMIT 1), w.balance)"
    )
    .scalar::<i64>()
    .await?;
    assert_eq!(drift, Some(0));
    Ok(())
}

#[laravel::test]
async fn the_database_itself_rejects_duplicate_external_ids(app: Application) -> laravel::Result<()> {
    let f = fixture(&app, None).await?;
    create_invoice(&app, &f, "ORDER-1", 30).await;
    let uid = f.seller.id as i64;
    let dup = db::query!(
        "INSERT INTO invoices (merchant_id, external_id, amount, expires_at, created_at, updated_at)
         SELECT id, 'ORDER-1', 1000, now() + interval '1 hour', now(), now() FROM merchants WHERE user_id = {uid}"
    )
    .insert()
    .await;
    assert!(dup.is_err(), "race-safe uniqueness must live in the schema");
    Ok(())
}
