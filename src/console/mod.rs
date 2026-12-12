mod inspire;

use laravel::db;
use laravel::schedule::{self, Schedule};

#[schedule::tasks]
fn schedule(schedule: &mut Schedule) {
    schedule.call(expire_invoices).every_minute();
    schedule.command("inspire").hourly();
}

async fn expire_invoices() -> laravel::Result<()> {
    db::query!(
        "UPDATE invoices SET status = 'expired', updated_at = now()
                WHERE status = 'pending' AND expires_at < now()"
    )
    .update()
    .await?;
    Ok(())
}
