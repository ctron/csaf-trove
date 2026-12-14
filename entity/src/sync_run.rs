use sea_orm::entity::prelude::*;
use time::OffsetDateTime;

#[sea_orm::model]
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "sync_runs")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub timestamp: OffsetDateTime,
    pub documents_changed: i64,
    pub duration_ms: Option<i64>,
    /// Documents reported as not found during the run; absent for older runs.
    pub documents_missing: Option<i64>,
    /// JSON list of completed phases with their start and end; absent for older runs.
    pub phases: Option<String>,
}

impl ActiveModelBehavior for ActiveModel {}
