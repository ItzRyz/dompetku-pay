use laravel::db;
use laravel::prelude::*;
use serde_json::{Value, json};

#[laravel::input]
#[validate(anyone)]
pub struct NewInvoice {
    #[validate(required)]
    api_key: String,
    #[validate(required, max_length(100))]
    external_id: String,
    #[validate(required)]
    amount: i64,
    #[validate(required)]
    expires_in_minutes: i64,
}

pub async fn create(Valid(form): Valid<NewInvoice>) -> laravel::Result<Json<Value>> {
    let key = form.api_key;
    let merchant_id = db::query!(
        "SELECT id FROM merchants WHERE api_key_hash = encode(sha256(convert_to({key}::text, 'UTF8')), 'hex')"
    )
    .scalar::<i64>()
    .await?
    .or_abort(401)?;

    laravel::abort_if(
        form.amount <= 0 || form.expires_in_minutes <= 0 || form.expires_in_minutes > 1440,
        422,
    )?;

    let ext = form.external_id;
    let dup = db::query!("SELECT 1 FROM invoices WHERE merchant_id = {merchant_id} AND external_id = {ext}")
        .select_one()
        .await?;
    laravel::abort_if(dup.is_some(), 409)?;

    let (amount, mins) = (form.amount, form.expires_in_minutes);
    let id = db::query!("SELECT gen_random_uuid()::text")
        .scalar::<String>()
        .await?
        .or_abort(500)?;
    db::query!("INSERT INTO invoices (id, merchant_id, external_id, amount, expires_at, created_at, updated_at)
                VALUES ({id}::uuid, {merchant_id}, {ext}, {amount}, now() + make_interval(mins => {mins}::int), now(), now())")
        .insert().await?;

    Ok(Json(json!({
        "id": id, "external_id": ext, "amount": amount, "status": "pending",
        "checkout_url": format!("/pay/{id}")
    })))
}
