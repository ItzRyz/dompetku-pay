use laravel::db;
use laravel::hash::{self, Password};

use crate::models::User;

pub async fn verify(user: &User, pin: &Password) -> laravel::Result<()> {
    let uid = user.id;
    let locked = db::query!("SELECT COALESCE(pin_locked_until > now(), false) FROM users WHERE id = {uid}")
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    laravel::abort_if(locked, 429)?;

    let Some(stored) = user.pin_hash.as_ref() else {
        laravel::abort!(428, "Atur PIN transaksi dulu.");
    };

    if hash::check(pin, stored).await {
        db::query!("UPDATE users SET pin_attempts = 0, pin_locked_until = NULL WHERE id = {uid}")
            .update()
            .await?;
        return Ok(());
    }

    db::query!(
        "UPDATE users SET pin_attempts = pin_attempts + 1,
                pin_locked_until = CASE WHEN pin_attempts + 1 >= 5
                                        THEN now() + interval '15 minutes'
                                        ELSE pin_locked_until END
                WHERE id = {uid}"
    )
    .update()
    .await?;
    laravel::abort!(422, "PIN salah.");
}
