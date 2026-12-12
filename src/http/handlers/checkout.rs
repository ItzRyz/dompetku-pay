use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::json;

use crate::jobs::send_webhook::SendWebhook;
use crate::models::User;
use crate::services::ledger;

fn ensure_uuid(id: &str) -> laravel::Result<()> {
    let ok = id.len() == 36 && id.bytes().all(|b| b == b'-' || b.is_ascii_hexdigit());
    laravel::abort_unless(ok, 404)
}

pub async fn show(_user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Page> {
    ensure_uuid(&id)?;
    let row = db::query!(
        "SELECT i.amount, i.status, i.expires_at < now() AS expired, m.name
                          FROM invoices i JOIN merchants m ON m.id = i.merchant_id
                          WHERE i.id = {id}::uuid"
    )
    .select_one()
    .await?
    .or_abort(404)?;
    Ok(inertia::render(
        "Pay/Show",
        props! {
            "id" => id,
            "merchant" => row.try_get::<String>("name")?,
            "amount" => row.try_get::<i64>("amount")?,
            "status" => row.try_get::<String>("status")?,
            "expired" => row.try_get::<bool>("expired")?,
        },
    ))
}

pub async fn pay(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Redirect> {
    ensure_uuid(&id)?;
    let info = db::query!(
        "SELECT i.amount, i.external_id, m.user_id AS merchant_user
                           FROM invoices i JOIN merchants m ON m.id = i.merchant_id
                           WHERE i.id = {id}::uuid"
    )
    .select_one()
    .await?
    .or_abort(404)?;
    let amount: i64 = info.try_get("amount")?;
    let external_id: String = info.try_get("external_id")?;
    let merchant_user: i64 = info.try_get("merchant_user")?;
    laravel::abort_if(merchant_user == (user.id as i64), 422)?;

    let (from_w, to_w) = (
        ledger::wallet_of(user.id as i64).await?,
        ledger::wallet_of(merchant_user).await?,
    );
    let key = format!("invoice-{id}");

    db::transaction(async |tx| {
        db::query!(
            tx,
            "UPDATE invoices SET status = 'paid', updated_at = now()
                        WHERE id = {id}::uuid AND status = 'pending' AND expires_at > now()
                        RETURNING 1"
        )
        .scalar::<i32>()
        .await?
        .or_abort(409)?;

        let tx_id = ledger::transfer_in(
            tx,
            from_w,
            to_w,
            amount,
            ledger::TxType::Payment,
            &key,
            Some("Pembayaran invoice"),
        )
        .await?;

        db::query!(
            tx,
            "UPDATE invoices SET transaction_id = {tx_id}::uuid WHERE id = {id}::uuid"
        )
        .update()
        .await?;

        let payload = json!({ "event": "invoice.paid", "invoice_id": id,
                              "external_id": external_id, "amount": amount })
        .to_string();
        let delivery_id = db::query!(
            tx,
            "INSERT INTO webhook_deliveries (invoice_id, payload, created_at, updated_at)
             VALUES ({id}::uuid, {payload}::text::json, now(), now()) RETURNING id"
        )
        .insert_returning_id()
        .await?
        .expect("delivery id");

        db::after_commit(async move || {
            SendWebhook { delivery_id }.dispatch().await?;
            Ok(())
        })
        .await
    })
    .await?;

    Ok(redirect!(show, id))
}
