use sea_orm_migration::prelude::*;

/// Records the phases of each sync run.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    /// Adds a nullable JSON list of phase timings; older runs have none.
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table(SyncRuns::Table)
                    .add_column(ColumnDef::new(SyncRuns::Phases).text())
                    .to_owned(),
            )
            .await
    }

    /// Removes the phase timings.
    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table(SyncRuns::Table)
                    .drop_column(SyncRuns::Phases)
                    .to_owned(),
            )
            .await
    }
}

/// Identifiers for the sync run phases migration.
#[derive(DeriveIden)]
enum SyncRuns {
    /// Recorded sync runs.
    Table,
    /// JSON list of completed phases with their start and end.
    Phases,
}
