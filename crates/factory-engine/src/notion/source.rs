//! The Notion database of a project as a source of work.

use std::cell::RefCell;

use factory_core::config::Config;

use super::{
    card_text, is_trusted, order_ready, setup_problems, CardText, Choice, NewPage, NotionClient,
    NotionError, OptionKind, Page, Schema,
};
use crate::tickets::fit_body;
use crate::{
    follow_ups, Driver, EngineError, Picked, Skip, SkipReason, WorkItem, WorkKey, WorkSource,
};

/// The cards of one Notion database. A pick changes nothing.
pub struct NotionSource<'a> {
    cfg: &'a Config,
    client: &'a NotionClient,
    /// The schema of the last read, for the calls that only write.
    schema: RefCell<Option<Schema>>,
}

impl<'a> NotionSource<'a> {
    pub fn new(cfg: &'a Config, client: &'a NotionClient) -> NotionSource<'a> {
        NotionSource {
            cfg,
            client,
            schema: RefCell::new(None),
        }
    }

    fn data_source(&self) -> Result<&str, EngineError> {
        self.cfg
            .notion_data_source
            .as_deref()
            .ok_or_else(|| EngineError::Msg("intake: notion_data_source is not set".to_string()))
    }

    fn read_schema(&self) -> Result<Schema, EngineError> {
        self.client
            .schema(self.data_source()?)
            .map_err(|e| notion_err("cannot read the database", e))
    }

    /// Runs `f` with the kept schema, which is read first when there is none.
    fn with_schema<T>(&self, f: impl FnOnce(&Schema) -> T) -> Result<T, EngineError> {
        let mut kept = self.schema.borrow_mut();
        let schema = match &mut *kept {
            Some(schema) => schema,
            empty => empty.insert(self.read_schema()?),
        };
        Ok(f(schema))
    }

    /// The status property with `value`, written as the database types it.
    fn status_choice<'s>(&'s self, value: &'s str) -> Result<Choice<'s>, EngineError> {
        let property = &self.cfg.notion_status_property;
        let kind = self
            .with_schema(|schema| schema.properties.get(property).and_then(|p| p.kind))?
            .ok_or_else(|| {
                EngineError::Msg(
                    "intake: the status property is not a status or a select".to_string(),
                )
            })?;
        Ok(Choice {
            property,
            kind,
            value,
        })
    }

    /// The app property with the app of this project. The setup check refuses a project with no
    /// app, so no card is picked without one.
    fn app_choice(&self) -> Choice<'_> {
        Choice {
            property: &self.cfg.notion_app_property,
            kind: OptionKind::Select,
            value: self.cfg.notion_app.as_deref().unwrap_or_default(),
        }
    }

    fn set_status(&self, card: &str, status: &str) -> Result<(), EngineError> {
        self.client
            .set_choice(card, &self.status_choice(status)?)
            .map_err(|e| notion_err("cannot set the card status", e))
    }

    fn comment(&self, card: &str, text: &str) -> Result<(), EngineError> {
        self.client
            .add_comment(card, text)
            .map_err(|e| notion_err("cannot comment on the card", e))
    }

    /// The card as it was read, or `None` when it changed while its text was read.
    fn read_card(&self, card: &Page) -> Result<Option<WorkItem>, EngineError> {
        let text = card_text(self.client, &card.id)
            .map_err(|e| notion_err("cannot read the card text", e))?;
        let again = self
            .client
            .page(&card.id)
            .map_err(|e| notion_err("cannot read the card", e))?;
        let seen = |page: &Page| {
            let choice = |property: &str| page.choices.get(property).cloned();
            (
                page.title.clone(),
                choice(&self.cfg.notion_status_property),
                choice(&self.cfg.notion_app_property),
                page.last_edited_by.clone(),
                page.last_edited_time.clone(),
                page.in_trash,
            )
        };
        if seen(card) != seen(&again) {
            return Ok(None);
        }
        let (body, refusal) = match text {
            CardText::Text(body) => (body, None),
            CardText::Refused(code) => (String::new(), Some(code)),
        };
        Ok(Some(WorkItem {
            key: WorkKey::card(&card.id)
                .ok_or_else(|| EngineError::Msg("intake: a card has a bad id".to_string()))?,
            title: card.title.clone(),
            body,
            refusal,
        }))
    }

    /// Files one backlog card for each follow-up in the spec of `job`. Returns how many the spec
    /// lists. It stops at the first failure.
    fn file_follow_ups(
        &self,
        driver: &Driver,
        item: &WorkItem,
        job: &str,
    ) -> Result<usize, EngineError> {
        let dir = driver.job_dir(&driver.job(job)?);
        let items = follow_ups(&std::fs::read_to_string(dir.join("spec.md"))?);
        if items.is_empty() {
            return Ok(0);
        }
        let title_property = self.with_schema(|schema| schema.title_property.clone())?;
        let choices = [
            self.app_choice(),
            self.status_choice(&self.cfg.notion_status_backlog)?,
        ];
        let footer = format!(
            "\n\nLeft over from https://www.notion.so/{}, filed by factory job {job}.",
            card_id(item)?
        );
        let data_source = self.data_source()?;
        for follow_up in &items {
            let page = NewPage {
                title_property: &title_property,
                title: &follow_up.title,
                choices: &choices,
                body: &fit_body(&follow_up.body, &footer),
            };
            self.client
                .create_page(data_source, &page)
                .map_err(|e| notion_err("cannot add a follow-up card", e))?;
        }
        Ok(items.len())
    }

    /// The cards that are ready for this project, first one first. `schema` must have no setup
    /// problems.
    pub(super) fn ready_cards(&self, schema: Schema) -> Result<Vec<Page>, EngineError> {
        *self.schema.borrow_mut() = Some(schema);
        let filter = [
            self.status_choice(&self.cfg.notion_status_ready)?,
            self.app_choice(),
        ];
        let pages = self
            .client
            .query(self.data_source()?, &filter)
            .map_err(|e| notion_err("cannot list the ready cards", e))?;
        Ok(order_ready(pages, self.cfg))
    }

    /// The line of the merged comment about the follow-ups: counts and fixed words only. A failure
    /// is logged and written to the job ledger, and never stops the move to done.
    fn follow_up_line(&self, driver: &Driver, item: &WorkItem, job: &str) -> String {
        match self.file_follow_ups(driver, item, job) {
            Ok(0) => "no follow-ups".to_string(),
            Ok(1) => "1 follow-up added as a new card".to_string(),
            Ok(n) => format!("{n} follow-ups added as new cards"),
            Err(e) => {
                let why = format!("notion follow-ups for job {job} failed: {e}");
                tracing::error!(event = "step.error", step = "notion_follow_ups", msg = %why);
                let written = driver.job(job).and_then(|job| {
                    // The ledger takes one line.
                    let line = why.split_whitespace().collect::<Vec<_>>().join(" ");
                    Ok(driver.ledger(&job).ruling(&line)?)
                });
                if let Err(e) = written {
                    tracing::error!(event = "step.error", step = "notion_follow_ups_ledger", msg = %e);
                }
                format!("follow-ups not fully added, see the spec of job {job}")
            }
        }
    }
}

fn notion_err(what: &str, error: NotionError) -> EngineError {
    EngineError::Msg(format!("intake: {what}: {error}"))
}

/// The page id of an item this source picked.
fn card_id(item: &WorkItem) -> Result<&str, EngineError> {
    card_of(&item.key)
}

/// The page id of a key of this source.
fn card_of(key: &WorkKey) -> Result<&str, EngineError> {
    match key {
        WorkKey::Card(id) => Ok(id),
        WorkKey::Issue(_) => Err(EngineError::Msg(format!(
            "intake: {} is not a Notion card",
            key.label()
        ))),
    }
}

impl WorkSource for NotionSource<'_> {
    fn pick(&self) -> Result<Picked, EngineError> {
        let schema = self.read_schema()?;
        let problems = setup_problems(&schema, self.cfg);
        if !problems.is_empty() {
            return Err(EngineError::Msg(format!(
                "intake: the Notion database does not fit the settings: {}",
                problems.join("; ")
            )));
        }
        let mut skipped = Vec::new();
        for card in self.ready_cards(schema)? {
            let key = WorkKey::card(&card.id)
                .ok_or_else(|| EngineError::Msg("intake: a card has a bad id".to_string()))?;
            let mut skip = |why: SkipReason, msg: &str| {
                tracing::warn!(event = "intake.skip", item = %key.label(), actor = %card.last_edited_by, msg);
                skipped.push(Skip {
                    key: key.clone(),
                    why,
                });
            };
            if !is_trusted(&card.last_edited_by, self.cfg) {
                skip(
                    SkipReason::CardEditor,
                    "the card was not last edited by a trusted user",
                );
                continue;
            }
            match self.read_card(&card)? {
                Some(item) => {
                    return Ok(Picked {
                        item: Some(item),
                        skipped,
                    })
                }
                None => skip(
                    SkipReason::CardChanged,
                    "the card changed while it was read",
                ),
            }
        }
        Ok(Picked {
            item: None,
            skipped,
        })
    }

    /// A card gets no comment for a skip.
    fn tell_skipped(&self, _skip: &Skip) -> Result<(), EngineError> {
        Ok(())
    }

    fn is_claimed(&self, key: &WorkKey) -> Result<bool, EngineError> {
        let page = self
            .client
            .page(card_of(key)?)
            .map_err(|e| notion_err("cannot read the card", e))?;
        Ok(!page.in_trash
            && page
                .choices
                .get(&self.cfg.notion_status_property)
                .is_some_and(|status| *status == self.cfg.notion_status_running))
    }

    fn claim(&self, item: &WorkItem) -> Result<(), EngineError> {
        self.set_status(card_id(item)?, &self.cfg.notion_status_running)
    }

    fn picked_up(&self, item: &WorkItem, jobs: &[String]) -> Result<(), EngineError> {
        let text = format!("factory picked this up as job {}", jobs.join(", "));
        self.comment(card_id(item)?, &text)
    }

    fn merged(&self, driver: &Driver, item: &WorkItem, jobs: &[String]) -> Result<(), EngineError> {
        let card = card_id(item)?;
        let last = jobs.last().map(String::as_str).unwrap_or_default();
        let line = self.follow_up_line(driver, item, last);
        self.set_status(card, &self.cfg.notion_status_done)?;
        self.comment(card, &format!("merged as job {}\n{line}", jobs.join(", ")))
    }

    /// Comments the reason code, its fixed sentence and the job. No local path goes into it.
    fn failed(&self, item: &WorkItem, code: &str, job: Option<&str>) -> Result<(), EngineError> {
        let card = card_id(item)?;
        self.set_status(card, &self.cfg.notion_status_failed)?;
        let mut text = format!("reason: {code}\n");
        if let Some(sentence) = crate::intake_refusal::sentence_of(code) {
            text.push_str(&sentence.replace("issue", "card"));
            text.push('\n');
        }
        text.push_str(crate::intake_refusal::DETAILS_LINE);
        if let Some(job) = job {
            text.push_str(&format!("\njob: {job}"));
        }
        self.comment(card, &text)
    }
}
