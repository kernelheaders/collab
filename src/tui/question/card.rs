// Copyright 2026 Stoolap Contributors
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

use super::{Action, App, tsp::Msg};
use tern_sdk::{Node, ui};

pub(in crate::tui) const OTHER: &str = "dock.question.other";

impl App {
    pub(in crate::tui) fn tern_question_editing(&self) -> bool {
        self.question_drafts.edit.is_some()
            && self.asks.is_empty()
            && self.panel.is_none()
            && self.sign_in.is_none()
            && !self.tape
            && !self.close_screen.confirming
    }

    pub(in crate::tui) fn question_card(&self) -> Option<Node<Msg>> {
        let card = self.questions.first()?;
        let id = card.id;
        let state = &self.question_drafts;
        let draft = state.drafts.get(&id);
        let page = draft.map_or(0, |d| d.page);
        let count = card.questions.len();
        let question = &card.questions[page];
        let answer = draft.and_then(|d| d.answers.get(page));
        let msg = |action| Msg::Question(id, page, action);
        let tag = ui::text(format!("@{} asks · {} / {count}", card.member, page + 1)).key("tag").role("collab.question.tag");
        let mut card = ui::col()
            .key("question")
            .role("collab.question")
            .child(tag)
            .child(ui::text(question.header.as_str()).key("header").role("collab.question.heading"))
            .child(ui::text(question.question.as_str()).key("prompt"));
        if let Some((_, _, prompt)) = state.edit.as_ref().filter(|(who, at, _)| (*who, *at) == (id, page)) {
            let cursor = prompt.text()[..prompt.cursor()].encode_utf16().count();
            let mut editor = ui::editor()
                .key("other")
                .text(prompt.text().to_owned())
                .cursor(cursor)
                .placeholder("Write your own answer")
                .variant(ui::InputVariant::Field)
                .max_lines(4u32)
                .sendable(true)
                .on_send(move |text| Msg::Question(id, page, Action::Other(text.to_owned())))
                .on_edit(move |e| Msg::Question(id, page, Action::EditText { from: e.from, to: e.to, text: e.text.clone(), cursor: e.cursor, len: e.len }));
            if prompt.all() && !prompt.text().is_empty() {
                editor = editor.anchor(0usize);
            }
            return Some(
                card.child(editor)
                    .child(footer().child(ui::button("Cancel edit").key("cancel").on_click(msg(Action::BackOther))).child(primary(
                        "save",
                        "Save answer",
                        msg(Action::SaveOther),
                    )))
                    .into(),
            );
        }
        card = card.child(ui::text(if question.multi { "Select all that apply." } else { "Select one answer." }).key("hint").role("collab.question.hint"));
        for (n, option) in question.options.iter().enumerate() {
            let on = answer.is_some_and(|a| a.selected.contains(&n));
            let mark = match (question.multi, on) {
                (false, false) => '○',
                (false, true) => '◉',
                (true, false) => '☐',
                (true, true) => '☑',
            };
            card = card.child(
                ui::col()
                    .key(n)
                    .role("collab.question.option")
                    .child(ui::button(format!("{mark} {}", option.label)).key("select").on(on).on_click(msg(Action::Toggle(n))))
                    .child(ui::text(option.description.as_str()).key("description")),
            );
        }
        card = card.child(ui::button("Other").key("edit").on_click(msg(Action::EditOther)));
        if let Some(answer) = answer.filter(|a| !a.other.is_empty()) {
            card = card.child(ui::text(answer.other.as_str()).key("custom"));
        }
        if let Some(error) = draft.and_then(|d| d.error.as_deref()) {
            card = card.child(ui::text(error).key("error").role("collab.question.error"));
        }
        let mut foot = footer().child(ui::button("Dismiss").key("dismiss").on_click(msg(Action::Close)));
        if page > 0 {
            foot = foot.child(ui::button("Back").key("back").on_click(msg(Action::Go(page - 1))));
        }
        foot = if page + 1 < count {
            foot.child(primary("next", "Next", msg(Action::Go(page + 1))))
        } else {
            foot.child(primary("send", "Send answers", msg(Action::Send)))
        };
        Some(card.child(foot).into())
    }
}

fn footer() -> ui::Row<Msg> {
    ui::row().key("foot").role("collab.question.foot").gap(ui::Gap::Sm)
}

fn primary(key: &str, label: &str, msg: Msg) -> ui::Button<Msg> {
    ui::button(label).key(key).variant(ui::ButtonVariant::Primary).on_click(msg)
}
