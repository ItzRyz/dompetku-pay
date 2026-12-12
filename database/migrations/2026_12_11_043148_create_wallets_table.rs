use laravel::db::{self, Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("wallets", |table| {
            table.id();
            table
                .foreign_id("user_id")
                .nullable()
                .unique()
                .constrained()
                .cascade_on_delete();
            table.boolean("is_system").default(false);
            table.big_integer("balance").default(0);
            table.timestamps();
            table.check("wallets_balance_check", col("balance").ge(0));
        })
        .await?;

    // Wallet sistem: sumber dana top up
    db::query!(
        tx,
        "INSERT INTO wallets (user_id, is_system, balance, created_at, updated_at)
                    VALUES (NULL, TRUE, 1000000000000, now(), now())"
    )
    .insert()
    .await?;

    Ok(())
}
