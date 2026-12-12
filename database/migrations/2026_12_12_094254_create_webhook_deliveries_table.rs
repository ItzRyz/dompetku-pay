use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("webhook_deliveries", |table| {
            table.id();
            table
                .foreign_uuid("invoice_id")
                .references("invoices")
                .cascade_on_delete();
            table.json("payload");
            table.integer("attempts").default(0);
            table.integer("last_status_code").nullable();
            table.timestamp("delivered_at").nullable();
            table.timestamps();
        })
        .await
}
