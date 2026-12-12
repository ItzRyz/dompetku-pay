use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::models::User;

#[laravel::input]
#[validate(anyone)]
pub struct NewMerchant {
    #[validate(required, max_length(100))]
    name: String,
    #[validate(max_length(255))]
    webhook_url: Option<String>,
}

pub async fn show(user: Authenticated<User>) -> laravel::Result<Page> {
    let uid = user.id;
    let row = db::query!("SELECT name, webhook_url FROM merchants WHERE user_id = {uid}")
        .select_one()
        .await?;
    let merchant = match row {
        Some(r) => props! { "name" => r.try_get::<String>("name")?,
        "webhook_url" => r.try_get::<Option<String>>("webhook_url")? },
        None => props! {},
    };
    Ok(inertia::render("Merchant/Show", props! { "merchant" => merchant }))
}

pub async fn register(user: Authenticated<User>, Valid(form): Valid<NewMerchant>) -> laravel::Result<Page> {
    let uid = user.id;
    let exists = db::query!("SELECT 1 FROM merchants WHERE user_id = {uid}")
        .select_one()
        .await?;
    laravel::abort_if(exists.is_some(), 409)?;

    let api_key = db::query!(
        "SELECT 'sk_' || replace(gen_random_uuid()::text, '-', '') || replace(gen_random_uuid()::text, '-', '')"
    )
    .scalar::<String>()
    .await?
    .or_abort(500)?;
    let secret = db::query!(
        "SELECT 'whsec_' || replace(gen_random_uuid()::text, '-', '') || replace(gen_random_uuid()::text, '-', '')"
    )
    .scalar::<String>()
    .await?
    .or_abort(500)?;
    let (name, url) = (form.name, form.webhook_url);

    db::query!("INSERT INTO merchants (user_id, name, api_key_hash, webhook_url, webhook_secret, created_at, updated_at)
                VALUES ({uid}, {name}, encode(sha256(convert_to({api_key}::text, 'UTF8')), 'hex'), {url}, {secret}, now(), now())")
        .insert().await?;

    Ok(inertia::render(
        "Merchant/Created",
        props! { "api_key" => api_key, "webhook_secret" => secret },
    ))
}
