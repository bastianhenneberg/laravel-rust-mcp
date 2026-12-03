use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("mcp_tokens", |table| {
            table.id();
            // Listed per account, on the profile and on the account's page...
            table.foreign_id("user_id").index().constrained().cascade_on_delete();
            table.string("name");
            table.string("secret_hash").length(64);
            table.boolean("read_only");
            table.jsonb("areas");
            table.timestamp("expires_at").nullable();
            table.timestamp("last_used_at").nullable();
            table.timestamps();
        })
        .await
}
