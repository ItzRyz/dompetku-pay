use laravel::db;
use laravel::prelude::*;
use laravel::queue::{Queueable, job};

use crate::services::webhook;

#[derive(Queueable)]
pub struct SendWebhook {
    pub delivery_id: i64,
}

#[job(tries = 5, backoff = [10.seconds(), 1.minutes(), 5.minutes(), 30.minutes()], timeout = 30.seconds())]
impl SendWebhook {
    async fn handle(self) -> laravel::Result<()> {
        let id = self.delivery_id;
        let row = db::query!(
            "SELECT d.payload::text AS payload, m.webhook_url, m.webhook_secret
                              FROM webhook_deliveries d
                              JOIN invoices i ON i.id = d.invoice_id
                              JOIN merchants m ON m.id = i.merchant_id
                              WHERE d.id = {id}"
        )
        .select_one()
        .await?
        .or_abort(404)?;

        let Some(url) = row.try_get::<Option<String>>("webhook_url")? else {
            return Ok(());
        };
        let payload: String = row.try_get("payload")?;
        let secret: String = row.try_get("webhook_secret")?;

        let ts = chrono_free_now();
        let sig = webhook::sign(&secret, ts, &payload);

        let resp = reqwest::Client::new()
            .post(&url)
            .header("content-type", "application/json")
            .header("x-dompetku-timestamp", ts.to_string())
            .header("x-dompetku-signature", sig)
            .body(payload)
            .send()
            .await;

        let code = resp.as_ref().map(|r| r.status().as_u16() as i32).unwrap_or(0);
        db::query!(
            "UPDATE webhook_deliveries SET attempts = attempts + 1, last_status_code = {code},
                    delivered_at = CASE WHEN {code} BETWEEN 200 AND 299 THEN now() ELSE delivered_at END,
                    updated_at = now() WHERE id = {id}"
        )
        .update()
        .await?;

        laravel::abort_if(!(200..300).contains(&code), 502)?;
        Ok(())
    }
}

fn chrono_free_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}
