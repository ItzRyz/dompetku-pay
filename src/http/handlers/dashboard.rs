use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia::{self, Page, props};

use crate::models::User;

pub async fn show(user: Authenticated<User>) -> laravel::Result<Page> {
    let user_id = user.id;
    let balance = db::query!("SELECT balance FROM wallets WHERE user_id = {user_id}")
        .scalar::<i64>()
        .await?
        .unwrap_or(0);

    Ok(inertia::render(
        "Dashboard",
        props! { "name" => &user.name, "balance" => balance },
    ))
}
