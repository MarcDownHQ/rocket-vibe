//! The workflow being edited, without its interface: the draft, what each
//! text field reads from it and writes to it, and the changes that move its
//! steps, headers and fields.

use std::collections::{HashMap, HashSet};

use rv_core::native::workflows::{
    self, Draft, FormField, FormFieldKind, HttpHeader, PEOPLE_PER_FIELD, Step, Trigger, WaitUnit,
};

/// A text the draft holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Slot {
    Name,
    Description,
    Command,
    Emoji,
    Contains,
    Timezone,
    Hour,
    Minute,
    Step(usize, Part),
}

/// A text of one step; a header or a form's field is named by its position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    Text,
    Wait,
    Url,
    HeaderName(usize),
    HeaderValue(usize),
    Body,
    Title,
    Label(usize),
    Options(usize),
    SaveAs,
}

impl Part {
    /// Whether variables may go in it.
    pub fn template(self) -> bool {
        matches!(self, Part::Text | Part::Url | Part::HeaderValue(_) | Part::Body)
    }
}

pub struct Model {
    pub draft: Draft,
    /// The unit each wait is told in: 60 seconds may stay so while they are typed.
    units: HashMap<usize, WaitUnit>,
    /// The fields nobody had labelled yet: their id follows the label typed.
    fresh: HashSet<(usize, usize)>,
    /// The person fields narrowed to a list, even an empty one.
    these: HashSet<(usize, usize)>,
}

/// A choice or a person may take several answers.
pub fn takes_several(kind: FormFieldKind) -> bool {
    matches!(kind, FormFieldKind::Choice | FormFieldKind::Person)
}

fn kept(text: &str) -> Option<String> {
    (!text.is_empty()).then(|| text.to_owned())
}

impl Model {
    pub fn new(draft: Draft) -> Self {
        let mut model =
            Model { draft, units: HashMap::default(), fresh: HashSet::default(), these: HashSet::default() };
        model.rebuilt();
        model
    }

    /// Reads again what goes with the steps, once they moved.
    fn rebuilt(&mut self) {
        self.units.clear();
        self.fresh.clear();
        self.these.clear();
        for (index, step) in self.draft.steps.iter().enumerate() {
            match step {
                Step::Wait { seconds } => {
                    self.units.insert(index, workflows::wait_parts(*seconds).1);
                }
                Step::Form { fields, .. } => {
                    for (position, field) in fields.iter().enumerate() {
                        if field.label.trim().is_empty() {
                            self.fresh.insert((index, position));
                        }
                        if !field.people.is_empty() {
                            self.these.insert((index, position));
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// Every text the draft holds now.
    pub fn slots(&self) -> Vec<Slot> {
        let mut slots = vec![Slot::Name, Slot::Description];
        match &self.draft.trigger {
            Trigger::Command { .. } => slots.push(Slot::Command),
            Trigger::Schedule { .. } => slots.extend([Slot::Hour, Slot::Minute, Slot::Timezone]),
            Trigger::ReactionAdded { .. } => slots.push(Slot::Emoji),
            Trigger::MessagePosted { .. } => slots.push(Slot::Contains),
            Trigger::MemberJoined { .. } | Trigger::Webhook {} => {}
        }
        for (index, step) in self.draft.steps.iter().enumerate() {
            let mut parts = Vec::new();
            match step {
                Step::Message { .. } => parts.push(Part::Text),
                Step::Wait { .. } => parts.push(Part::Wait),
                Step::Http { headers, .. } => {
                    parts.extend([Part::Url, Part::Body]);
                    parts.extend((0..headers.len()).flat_map(|at| [Part::HeaderName(at), Part::HeaderValue(at)]));
                }
                Step::Form { fields, .. } => {
                    parts.push(Part::Title);
                    parts.extend((0..fields.len()).flat_map(|at| [Part::Label(at), Part::Options(at)]));
                }
            }
            if !matches!(step, Step::Wait { .. }) {
                parts.push(Part::SaveAs);
            }
            slots.extend(parts.into_iter().map(|part| Slot::Step(index, part)));
        }
        slots
    }

    pub fn read(&self, slot: Slot) -> Option<String> {
        let time = |time: &str| workflows::time_parts(time).unwrap_or((9, 0));
        Some(match (slot, &self.draft.trigger) {
            (Slot::Name, _) => self.draft.name.clone(),
            (Slot::Description, _) => self.draft.description.clone(),
            (Slot::Command, Trigger::Command { name }) => name.clone(),
            (Slot::Emoji, Trigger::ReactionAdded { emoji, .. }) => emoji.clone().unwrap_or_default(),
            (Slot::Contains, Trigger::MessagePosted { contains, .. }) => contains.clone(),
            (Slot::Timezone, Trigger::Schedule { timezone, .. }) => timezone.clone(),
            (Slot::Hour, Trigger::Schedule { time: at, .. }) => time(at).0.to_string(),
            (Slot::Minute, Trigger::Schedule { time: at, .. }) => time(at).1.to_string(),
            (Slot::Step(index, part), _) => match (part, self.draft.steps.get(index)?) {
                (Part::Text, Step::Message { text, .. }) => text.clone(),
                (Part::Wait, Step::Wait { seconds }) => (seconds / self.unit(index).seconds()).to_string(),
                (Part::Url, Step::Http { url, .. }) => url.clone(),
                (Part::Body, Step::Http { body, .. }) => body.clone().unwrap_or_default(),
                (Part::HeaderName(at), Step::Http { headers, .. }) => headers.get(at)?.name.clone(),
                (Part::HeaderValue(at), Step::Http { headers, .. }) => headers.get(at)?.value.clone(),
                (Part::Title, Step::Form { title, .. }) => title.clone(),
                (Part::Label(at), Step::Form { fields, .. }) => fields.get(at)?.label.clone(),
                (Part::Options(at), Step::Form { fields, .. }) => fields.get(at)?.options.join(", "),
                (Part::SaveAs, Step::Message { save_as, .. } | Step::Http { save_as, .. }) => {
                    save_as.clone().unwrap_or_default()
                }
                (Part::SaveAs, Step::Form { save_as, .. }) => save_as.clone(),
                _ => return None,
            },
            _ => return None,
        })
    }

    /// Puts what was typed in the draft; a number out of its range changes nothing.
    pub fn write(&mut self, slot: Slot, text: &str) {
        let number = |last: u32| text.trim().parse::<u32>().ok().filter(|value| *value <= last);
        match (slot, &mut self.draft.trigger) {
            (Slot::Name, _) => self.draft.name = text.to_owned(),
            (Slot::Description, _) => self.draft.description = text.to_owned(),
            (Slot::Command, Trigger::Command { name }) => *name = text.to_owned(),
            (Slot::Emoji, Trigger::ReactionAdded { emoji, .. }) => *emoji = kept(text.trim().trim_matches(':')),
            (Slot::Contains, Trigger::MessagePosted { contains, .. }) => *contains = text.to_owned(),
            (Slot::Timezone, Trigger::Schedule { timezone, .. }) => *timezone = text.trim().to_owned(),
            (Slot::Hour, Trigger::Schedule { time, .. }) => {
                if let Some(hour) = number(23) {
                    let minute = workflows::time_parts(time).map_or(0, |(_, minute)| minute);
                    *time = workflows::time_text(hour, minute);
                }
            }
            (Slot::Minute, Trigger::Schedule { time, .. }) => {
                if let Some(minute) = number(59) {
                    let hour = workflows::time_parts(time).map_or(9, |(hour, _)| hour);
                    *time = workflows::time_text(hour, minute);
                }
            }
            (Slot::Step(index, part), _) => self.write_step(index, part, text),
            _ => {}
        }
    }

    fn write_step(&mut self, index: usize, part: Part, text: &str) {
        let unit = self.unit(index);
        let Some(step) = self.draft.steps.get_mut(index) else { return };
        match (part, step) {
            (Part::Text, Step::Message { text: held, .. }) => *held = text.to_owned(),
            (Part::Wait, Step::Wait { seconds }) => {
                let amount = text.trim().parse().ok().filter(|n| (1..=workflows::WAIT_SECONDS).contains(n));
                if let Some(amount) = amount {
                    *seconds = workflows::wait_seconds(amount, unit);
                }
            }
            (Part::Url, Step::Http { url, .. }) => *url = text.to_owned(),
            (Part::Body, Step::Http { body, .. }) => *body = kept(text),
            (Part::HeaderName(at), Step::Http { headers, .. }) => {
                if let Some(header) = headers.get_mut(at) {
                    header.name = text.to_owned();
                }
            }
            (Part::HeaderValue(at), Step::Http { headers, .. }) => {
                if let Some(header) = headers.get_mut(at) {
                    header.value = text.to_owned();
                }
            }
            (Part::Title, Step::Form { title, .. }) => *title = text.to_owned(),
            (Part::Label(at), Step::Form { fields, .. }) => {
                let others: Vec<String> =
                    fields.iter().enumerate().filter(|(i, _)| *i != at).map(|(_, f)| f.id.clone()).collect();
                if let Some(field) = fields.get_mut(at) {
                    field.label = text.to_owned();
                    if self.fresh.contains(&(index, at)) {
                        field.id = workflows::identifier(text, &others);
                    }
                }
            }
            (Part::Options(at), Step::Form { fields, .. }) => {
                if let Some(field) = fields.get_mut(at) {
                    field.options =
                        text.split(',').map(|o| o.trim().to_owned()).filter(|option| !option.is_empty()).collect();
                }
            }
            (Part::SaveAs, Step::Message { save_as, .. } | Step::Http { save_as, .. }) => *save_as = kept(text.trim()),
            (Part::SaveAs, Step::Form { save_as, .. }) => *save_as = text.trim().to_owned(),
            _ => {}
        }
    }

    pub fn unit(&self, index: usize) -> WaitUnit {
        self.units.get(&index).copied().unwrap_or(WaitUnit::Seconds)
    }

    /// The same number in another unit.
    pub fn set_unit(&mut self, index: usize, unit: WaitUnit) {
        let amount = self.read(Slot::Step(index, Part::Wait));
        self.units.insert(index, unit);
        if let Some(amount) = amount {
            self.write(Slot::Step(index, Part::Wait), &amount);
        }
    }

    /// The room of a step, or of the trigger.
    pub fn room(&self, step: Option<usize>) -> Option<&str> {
        match step {
            Some(index) => match self.draft.steps.get(index)? {
                Step::Message { room, .. } | Step::Form { room, .. } => Some(room),
                _ => None,
            },
            None => match &self.draft.trigger {
                Trigger::Schedule { room, .. }
                | Trigger::MemberJoined { room }
                | Trigger::ReactionAdded { room, .. }
                | Trigger::MessagePosted { room, .. } => Some(room),
                _ => None,
            },
        }
    }

    pub fn set_room(&mut self, step: Option<usize>, id: String) {
        match step {
            Some(index) => {
                if let Some(Step::Message { room, .. } | Step::Form { room, .. }) = self.draft.steps.get_mut(index) {
                    *room = id;
                }
            }
            None => {
                if let Trigger::Schedule { room, .. }
                | Trigger::MemberJoined { room }
                | Trigger::ReactionAdded { room, .. }
                | Trigger::MessagePosted { room, .. } = &mut self.draft.trigger
                {
                    *room = id;
                }
            }
        }
    }

    /// One day of a weekly schedule, 1 for Monday.
    pub fn set_day(&mut self, day: u8, on: bool) {
        if let Trigger::Schedule { days, .. } = &mut self.draft.trigger {
            days.retain(|other| *other != day);
            if on {
                days.push(day);
                days.sort_unstable();
            }
        }
    }

    /// Where a variable goes in a step when no field of it was chosen.
    pub fn template(&self, index: usize) -> Option<Part> {
        match self.draft.steps.get(index)? {
            Step::Message { .. } => Some(Part::Text),
            Step::Http { .. } => Some(Part::Url),
            _ => None,
        }
    }

    /// Adds a step of this kind, or says it cannot: the workflow is full.
    pub fn add_step(&mut self, kind: &str) -> bool {
        if self.draft.steps.len() >= workflows::STEPS_PER_WORKFLOW {
            return false;
        }
        self.draft.steps.extend(workflows::new_step(kind, &self.draft.trigger, &self.draft.steps));
        self.rebuilt();
        true
    }

    pub fn swap_steps(&mut self, a: usize, b: usize) {
        if a.max(b) < self.draft.steps.len() {
            self.draft.steps.swap(a, b);
            self.rebuilt();
        }
    }

    pub fn remove_step(&mut self, index: usize) {
        if index < self.draft.steps.len() {
            self.draft.steps.remove(index);
            self.rebuilt();
        }
    }

    fn headers(&mut self, index: usize) -> Option<&mut Vec<HttpHeader>> {
        match self.draft.steps.get_mut(index)? {
            Step::Http { headers, .. } => Some(headers),
            _ => None,
        }
    }

    pub fn add_header(&mut self, index: usize) {
        if let Some(headers) = self.headers(index).filter(|headers| headers.len() < workflows::HTTP_HEADERS) {
            headers.push(HttpHeader { name: String::new(), value: String::new() });
        }
    }

    pub fn remove_header(&mut self, index: usize, position: usize) {
        if let Some(headers) = self.headers(index).filter(|headers| position < headers.len()) {
            headers.remove(position);
        }
    }

    fn fields(&mut self, index: usize) -> Option<&mut Vec<FormField>> {
        match self.draft.steps.get_mut(index)? {
            Step::Form { fields, .. } => Some(fields),
            _ => None,
        }
    }

    pub fn add_field(&mut self, index: usize) {
        if let Some(fields) = self.fields(index).filter(|fields| fields.len() < workflows::FORM_FIELDS) {
            let taken: Vec<String> = fields.iter().map(|f| f.id.clone()).collect();
            fields.push(FormField {
                id: workflows::identifier("field", &taken),
                label: String::new(),
                kind: FormFieldKind::Text,
                options: vec![],
                people: vec![],
                multiple: false,
                required: false,
            });
            self.rebuilt();
        }
    }

    pub fn remove_field(&mut self, index: usize, position: usize) {
        if let Some(fields) = self.fields(index).filter(|fields| position < fields.len()) {
            fields.remove(position);
            self.rebuilt();
        }
    }

    pub fn edit_field(&mut self, index: usize, position: usize, change: impl FnOnce(&mut FormField)) {
        if let Some(field) = self.fields(index).and_then(|fields| fields.get_mut(position)) {
            change(field);
        }
    }

    /// Another kind of answer: what the new one has no use for goes.
    pub fn set_kind(&mut self, index: usize, position: usize, kind: FormFieldKind) {
        self.edit_field(index, position, |field| {
            field.kind = kind;
            if kind != FormFieldKind::Person {
                field.people.clear();
            }
            if !takes_several(kind) {
                field.multiple = false;
            }
        });
        if kind != FormFieldKind::Person {
            self.these.remove(&(index, position));
        }
    }

    /// Whether a person field is narrowed to a list.
    pub fn listed(&self, index: usize, position: usize) -> bool {
        self.these.contains(&(index, position))
    }

    /// Any member of the room, or only the people listed.
    pub fn set_listed(&mut self, index: usize, position: usize, listed: bool) {
        if listed {
            self.these.insert((index, position));
        } else {
            self.these.remove(&(index, position));
            self.edit_field(index, position, |field| field.people.clear());
        }
    }

    /// Adds a person to a field's list, or says it is full.
    pub fn add_person(&mut self, index: usize, position: usize, id: &str) -> bool {
        let mut added = true;
        self.edit_field(index, position, |field| {
            if field.people.len() >= PEOPLE_PER_FIELD {
                added = false;
            } else if !field.people.iter().any(|person| person == id) {
                field.people.push(id.to_owned());
            }
        });
        added
    }

    pub fn remove_person(&mut self, index: usize, position: usize, id: &str) {
        self.edit_field(index, position, |field| field.people.retain(|person| person != id));
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    fn model(kinds: &[&str]) -> Model {
        let mut model = Model::new(Draft::new("bot"));
        for kind in kinds {
            assert!(model.add_step(kind));
        }
        model
    }

    fn field(model: &Model, index: usize, position: usize) -> &FormField {
        match &model.draft.steps[index] {
            Step::Form { fields, .. } => &fields[position],
            other => panic!("not a form: {other:?}"),
        }
    }

    #[test]
    fn every_slot_reads_back_what_was_written() {
        let mut model = model(&["message", "http", "form"]);
        model.add_header(1);
        for slot in model.slots() {
            let text = if matches!(slot, Slot::Step(_, Part::Options(_))) { "one, two" } else { "typed" };
            model.write(slot, text);
            assert_eq!(model.read(slot).as_deref(), Some(text), "{slot:?}");
        }
    }

    #[test]
    fn each_trigger_has_its_own_texts() {
        let mut model = model(&[]);
        for (kind, slots) in [
            ("schedule", vec![Slot::Hour, Slot::Minute, Slot::Timezone]),
            ("reaction_added", vec![Slot::Emoji]),
            ("message_posted", vec![Slot::Contains]),
            ("webhook", vec![]),
        ] {
            model.draft.trigger = workflows::new_trigger(kind, &model.draft.trigger).unwrap();
            assert_eq!(model.slots()[2..], slots);
            assert!(slots.iter().all(|slot| model.read(*slot).is_some()));
            assert_eq!(model.read(Slot::Command), None);
        }
    }

    #[test]
    fn a_time_out_of_the_day_leaves_the_schedule() {
        let mut model = model(&[]);
        model.draft.trigger = workflows::new_trigger("schedule", &model.draft.trigger).unwrap();
        model.write(Slot::Hour, "7");
        model.write(Slot::Minute, "5");
        for wrong in ["24", "", "-1", "ten"] {
            model.write(Slot::Hour, wrong);
        }
        model.write(Slot::Minute, "60");
        let Trigger::Schedule { time, .. } = &model.draft.trigger else { panic!() };
        assert_eq!(time, "07:05");
    }

    #[test]
    fn the_days_of_a_week_stay_sorted_and_single() {
        let mut model = model(&[]);
        model.draft.trigger = workflows::new_trigger("schedule", &model.draft.trigger).unwrap();
        for day in 1..=7 {
            model.set_day(day, false);
        }
        for day in [5, 1, 5] {
            model.set_day(day, true);
        }
        let Trigger::Schedule { days, .. } = &model.draft.trigger else { panic!() };
        assert_eq!(*days, [1, 5]);
    }

    #[test]
    fn a_wait_keeps_its_number_when_its_unit_changes() {
        let mut model = model(&["wait"]);
        let amount = Slot::Step(0, Part::Wait);
        assert_eq!((model.read(amount).as_deref(), model.unit(0)), (Some("1"), WaitUnit::Minutes));
        model.write(amount, "3");
        model.set_unit(0, WaitUnit::Hours);
        assert_eq!(model.draft.steps[0], Step::Wait { seconds: 3 * 3600 });
        model.set_unit(0, WaitUnit::Seconds);
        model.write(amount, "60");
        assert_eq!((model.read(amount).as_deref(), model.unit(0)), (Some("60"), WaitUnit::Seconds));
    }

    #[test]
    fn a_moved_step_takes_its_texts_along() {
        let mut model = model(&["message", "wait"]);
        model.write(Slot::Step(0, Part::Text), "hello");
        model.swap_steps(0, 1);
        assert_eq!(model.read(Slot::Step(1, Part::Text)).as_deref(), Some("hello"));
        assert_eq!(model.unit(0), WaitUnit::Minutes);
        model.swap_steps(1, 2);
        model.remove_step(1);
        assert_eq!(model.draft.steps.len(), 1);
        assert_eq!(model.template(0), None);
    }

    #[test]
    fn a_new_field_takes_its_id_from_its_label_until_it_is_kept() {
        let mut model = model(&["form"]);
        model.write(Slot::Step(0, Part::Label(0)), "How was it");
        let id = field(&model, 0, 0).id.clone();
        assert_eq!(id, workflows::identifier("How was it", &[]));
        model.add_field(0);
        model.write(Slot::Step(0, Part::Label(0)), "Another name");
        assert_eq!(field(&model, 0, 0).id, id);
        model.write(Slot::Step(0, Part::Label(1)), "How was it");
        assert_ne!(field(&model, 0, 1).id, id);
    }

    #[test]
    fn another_kind_drops_what_it_has_no_use_for() {
        let mut model = model(&["form"]);
        model.set_kind(0, 0, FormFieldKind::Person);
        model.set_listed(0, 0, true);
        assert!(model.add_person(0, 0, "bea") && model.add_person(0, 0, "bea"));
        model.edit_field(0, 0, |field| field.multiple = true);
        assert_eq!(field(&model, 0, 0).people, ["bea"]);
        model.set_kind(0, 0, FormFieldKind::Choice);
        assert!(field(&model, 0, 0).people.is_empty() && field(&model, 0, 0).multiple && !model.listed(0, 0));
        model.set_kind(0, 0, FormFieldKind::Number);
        assert!(!field(&model, 0, 0).multiple);
    }

    #[test]
    fn a_full_list_takes_nobody_and_any_member_empties_it() {
        let mut model = model(&["form"]);
        model.set_listed(0, 0, true);
        for n in 0..PEOPLE_PER_FIELD {
            assert!(model.add_person(0, 0, &n.to_string()));
        }
        assert!(!model.add_person(0, 0, "one more"));
        model.remove_person(0, 0, "0");
        assert!(model.add_person(0, 0, "one more"));
        model.set_listed(0, 0, false);
        assert!(field(&model, 0, 0).people.is_empty());
    }

    #[test]
    fn steps_headers_and_fields_stop_at_their_limits() {
        let mut model = model(&["http", "form"]);
        for _ in 0..30 {
            model.add_header(0);
            model.add_field(1);
        }
        let Step::Http { headers, .. } = &model.draft.steps[0] else { panic!() };
        assert_eq!(headers.len(), workflows::HTTP_HEADERS);
        let Step::Form { fields, .. } = &model.draft.steps[1] else { panic!() };
        assert_eq!(fields.len(), workflows::FORM_FIELDS);
        while model.draft.steps.len() < workflows::STEPS_PER_WORKFLOW {
            assert!(model.add_step("wait"));
        }
        assert!(!model.add_step("wait"));
    }
}
