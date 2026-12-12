use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("ledger_entries", |table| {
            table.id();
            table.foreign_uuid("transaction_id").constrained();
            table.foreign_id("wallet_id").constrained();
            table.string("direction");
            table.big_integer("amount");
            table.big_integer("balance_after");
            table.timestamps();
            table.index(["wallet_id", "created_at"]);
        })
        .await
}
