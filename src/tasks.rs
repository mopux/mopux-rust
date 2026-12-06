use serde::{Deserialize, Serialize, Serializer};

use crate::{ApiResponse, Body, Error, Tasks, Transport};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum TaskPriority {
    Low = 0,
    Normal = 1,
    High = 2,
    Maximum = 9,
}

impl Serialize for TaskPriority {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u8(*self as u8)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum TaskStatus {
    Pending = 0,
    InProgress = 1,
    Review = 2,
    Done = 3,
}

impl Serialize for TaskStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u8(*self as u8)
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct TaskCreate {
    pub project_id: i64,
    pub group_id: i64,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<TaskStatus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<TaskPriority>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date_start: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date_end: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hours_expected: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hours_inverted: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assignees: Option<Vec<i64>>,
}

impl TaskCreate {
    pub fn new(project_id: i64, group_id: i64, title: impl Into<String>) -> Self {
        Self {
            project_id,
            group_id,
            title: title.into(),
            description: None,
            status: None,
            priority: None,
            date_start: None,
            date_end: None,
            hours_expected: None,
            hours_inverted: None,
            tags: None,
            assignees: None,
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[non_exhaustive]
pub struct CreatedTask {
    pub id: i64,
}

impl<T: Transport> Tasks<'_, T> {
    /// Creates a task with one request. The caller decides how to handle failures.
    pub async fn create(&self, input: &TaskCreate) -> Result<CreatedTask, Error> {
        let response: ApiResponse<CreatedTask> = self
            .0
            .request(
                http::Method::POST,
                &["tasks"],
                &[],
                Body::json(input)?,
                true,
            )
            .await?;
        Ok(response.data)
    }
}
