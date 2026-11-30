use chrono::{DateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};

use super::MonitorHistory;
use crate::{Result, invalid};

const CLAIM_TIME: TimeDelta = TimeDelta::minutes(2);

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Schedule {
    every_hours: u16,
    due_at: DateTime<Utc>,
}

/// A feed's due time identifies one slot. The start time fences a recovered attempt of the slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RefreshTicket {
    pub due_at: DateTime<Utc>,
    pub started_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScheduledCheck {
    pub ticket: RefreshTicket,
    pub finished_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct ScheduleView {
    pub every_hours: u16,
    pub due_at: DateTime<Utc>,
    pub eligible_at: DateTime<Utc>,
    pub last_check: Option<ScheduledCheck>,
}

impl MonitorHistory {
    pub fn set_schedule(&mut self, hours: Option<u16>, now: DateTime<Utc>) -> Result<()> {
        let Some(every_hours) = hours else {
            self.schedule = None;
            return Ok(());
        };
        let interval = interval(every_hours)?;
        if self
            .schedule
            .is_some_and(|schedule| schedule.every_hours == every_hours)
        {
            return Ok(());
        }
        let due_at = match self.last_scheduled {
            // A changed schedule starts a different slot, even after a clock correction.
            Some(last) if last.ticket.due_at >= now => last
                .ticket
                .due_at
                .checked_add_signed(TimeDelta::nanoseconds(1))
                .ok_or_else(|| invalid("The new schedule is outside the supported calendar."))?,
            _ => now,
        };
        if due_at.checked_add_signed(interval).is_none() {
            return Err(invalid(
                "The new schedule is outside the supported calendar.",
            ));
        }
        self.schedule = Some(Schedule {
            every_hours,
            due_at,
        });
        Ok(())
    }

    pub fn schedule_view(&self) -> Option<ScheduleView> {
        let schedule = self.schedule?;
        let eligible_at = match self.last_scheduled {
            Some(last) if last.ticket.due_at == schedule.due_at && last.finished_at.is_none() => {
                last.ticket
                    .started_at
                    .checked_add_signed(CLAIM_TIME)
                    .unwrap_or(DateTime::<Utc>::MAX_UTC)
            }
            _ => schedule.due_at,
        };
        Some(ScheduleView {
            every_hours: schedule.every_hours,
            due_at: schedule.due_at,
            eligible_at,
            last_check: self.last_scheduled,
        })
    }

    pub fn claim_scheduled(&mut self, now: DateTime<Utc>) -> Option<RefreshTicket> {
        let schedule = self
            .schedule_view()
            .filter(|schedule| schedule.eligible_at <= now)?;
        let ticket = RefreshTicket {
            due_at: schedule.due_at,
            started_at: now,
        };
        self.last_scheduled = Some(ScheduledCheck {
            ticket,
            finished_at: None,
        });
        Some(ticket)
    }

    pub fn finish_scheduled(&mut self, ticket: RefreshTicket, at: DateTime<Utc>) -> Result<bool> {
        let Some(schedule) = self
            .schedule
            .as_mut()
            .filter(|schedule| schedule.due_at == ticket.due_at)
        else {
            return Ok(false);
        };
        let Some(check) = self
            .last_scheduled
            .as_mut()
            .filter(|check| check.ticket == ticket && check.finished_at.is_none())
        else {
            return Ok(false);
        };
        if at < ticket.started_at {
            return Err(invalid(
                "A scheduled check cannot finish before it started.",
            ));
        }
        // One check after reopening covers the current data window, even after many missed slots.
        schedule.due_at = at
            .checked_add_signed(interval(schedule.every_hours)?)
            .ok_or_else(|| invalid("The next refresh is outside the supported calendar."))?;
        check.finished_at = Some(at);
        Ok(true)
    }

    pub(super) fn validate_schedule(&self) -> Result<()> {
        if let Some(schedule) = self.schedule {
            interval(schedule.every_hours)?;
        }
        if self.last_scheduled.is_some_and(|check| {
            check.ticket.started_at < check.ticket.due_at
                || check
                    .finished_at
                    .is_some_and(|finished| finished < check.ticket.started_at)
                || self.schedule.is_some_and(|schedule| {
                    schedule.due_at < check.ticket.due_at
                        || (schedule.due_at == check.ticket.due_at && check.finished_at.is_some())
                })
        }) {
            return Err(invalid(
                "The saved refresh schedule has inconsistent check times.",
            ));
        }
        Ok(())
    }
}

fn interval(hours: u16) -> Result<TimeDelta> {
    if !(1..=168).contains(&hours) {
        return Err(invalid("Set automatic refresh between 1 and 168 hours."));
    }
    Ok(TimeDelta::hours(i64::from(hours)))
}
