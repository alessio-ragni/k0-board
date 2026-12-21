//! The cards Claude waits on: a question, a plan, a permission.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::path::Path;
use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::text::TextView;
use gpui_kit::component::{ActiveTheme as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use k0_engine::conversation::{Ask, AskKind, Question};
use k0_engine::wire::Mode;

use crate::look;
use crate::session_view::SessionView;

/// What has been picked and typed on a card that is still open.
pub struct Draft {
    picked: Vec<BTreeSet<usize>>,
    written: Vec<Entity<TextareaState>>,
    /// Where each box for one's own words was last drawn: the list under `/` is placed in it.
    drawn: Vec<Rc<Cell<Bounds<Pixels>>>>,
    /// Where the arrows are on a card of questions: the question, and the line in it — a choice, or,
    /// after the last one, the box for one's own words. One past the last question is Answer.
    /// The question the arrows are on is the one being answered: one at a time, the next one
    /// coming up by itself once this one has its answer.
    pub at: (usize, usize),
    /// How many questions the card asks.
    count: usize,
    pub _subscriptions: Vec<Subscription>,
}

impl Draft {
    pub fn new(ask: &Ask, window: &mut Window, cx: &mut App) -> Self {
        let hints: Vec<&'static str> = match &ask.kind {
            AskKind::Questions(questions) => questions.iter().map(|_| "Or answer in your own words").collect(),
            // What should change in a plan is written in the message box, which is right there.
            AskKind::Plan(_) => vec![],
            AskKind::Permission { .. } => vec!["Why not, or what to do instead"],
        };
        let questions = matches!(ask.kind, AskKind::Questions(_));
        Draft {
            picked: vec![BTreeSet::new(); hints.len()],
            drawn: hints.iter().map(|_| Rc::default()).collect(),
            written: hints
                .into_iter()
                .map(|hint| {
                    cx.new(|cx| {
                        let mut input = TextareaState::new(window, cx).auto_grow(1, 8).placeholder(hint);
                        // Own words end with Enter, as a choice does; Shift and Enter starts a line.
                        input.set_submit_on_enter(questions, cx);
                        input
                    })
                })
                .collect(),
            at: (0, 0),
            count: match &ask.kind {
                AskKind::Questions(questions) => questions.len(),
                _ => 0,
            },
            _subscriptions: Vec::new(),
        }
    }

    /// The question open on the card: the one the arrows are on, or the last one while they are
    /// on Answer.
    pub fn question(&self) -> usize {
        self.at.0.min(self.count.saturating_sub(1))
    }

    /// Up or down one line, across the questions and on to Answer, once it is there.
    pub fn step(&mut self, questions: &[Question], down: bool, cx: &App) {
        let ready = self.answers(questions, cx).is_some();
        let lines: Vec<(usize, usize)> = questions
            .iter()
            .enumerate()
            .flat_map(|(q, question)| (0..=question.choices.len()).map(move |c| (q, c)))
            .chain(ready.then_some((questions.len(), 0)))
            .collect();
        let now = lines.iter().position(|l| *l == self.at).unwrap_or(0);
        let next = if down { (now + 1).min(lines.len() - 1) } else { now.saturating_sub(1) };
        self.at = lines[next];
    }

    /// The next question still without an answer: after this one, then from the first. Nothing
    /// when no other is missing one.
    pub fn next_missing(&self, questions: &[Question], from: usize, cx: &App) -> Option<usize> {
        let said = self.said(questions, cx);
        (1..said.len()).map(|n| (from + n) % said.len()).find(|q| said[*q].is_empty())
    }

    /// An answer taken back while the arrows were on Answer: they go back to the last question.
    pub fn settle(&mut self, questions: &[Question], cx: &App) {
        if self.at.0 >= questions.len() && self.answers(questions, cx).is_none() {
            let last = self.question();
            self.at = (last, questions.get(last).map_or(0, |q| q.choices.len()));
        }
    }

    /// Picked with Enter: a single choice is set, never taken back; one of many is turned over.
    pub fn choose(&mut self, question: usize, choice: usize, many: bool) {
        if many || !self.picked[question].contains(&choice) {
            self.pick(question, choice, many);
        }
    }

    /// Something of the person's own is written on the card.
    pub fn own_words(&self, cx: &App) -> bool {
        self.written.iter().any(|w| !w.read(cx).value().trim().is_empty())
    }

    /// How many boxes for one's own words the card has.
    pub fn count_words(&self) -> usize {
        self.written.len()
    }

    /// Where the person's own words for a question go.
    pub fn words(&self, ix: usize) -> Option<&Entity<TextareaState>> {
        self.written.get(ix)
    }

    /// Where the box for the own words of this question was last drawn.
    pub fn drawn(&self, ix: usize) -> Option<&Rc<Cell<Bounds<Pixels>>>> {
        self.drawn.get(ix)
    }

    pub fn written(&self, ix: usize, cx: &App) -> String {
        self.written[ix].read(cx).value().trim().to_string()
    }

    /// The question has a choice picked.
    pub fn answered(&self, question: usize) -> bool {
        self.picked.get(question).is_some_and(|p| !p.is_empty())
    }

    pub fn pick(&mut self, question: usize, choice: usize, many: bool) {
        let picked = &mut self.picked[question];
        if picked.remove(&choice) {
            return;
        }
        if !many {
            picked.clear();
        }
        picked.insert(choice);
    }

    /// What each question got, picked and written; empty where nothing was.
    fn said(&self, questions: &[Question], cx: &App) -> Vec<String> {
        questions
            .iter()
            .enumerate()
            .map(|(ix, q)| {
                let said: Vec<&str> = self.picked[ix].iter().map(|c| q.choices[*c].label.as_str()).collect();
                let own = self.written(ix, cx);
                let answer = said.join(", ");
                if own.is_empty() { answer } else if answer.is_empty() { own } else { format!("{answer} — {own}") }
            })
            .collect()
    }

    /// The answers to send: one per question, a choice, words of one's own, or both. Nothing while
    /// even one question has neither: Answer is not there until then.
    pub fn answers(&self, questions: &[Question], cx: &App) -> Option<Vec<(String, String)>> {
        let said = self.said(questions, cx);
        if said.iter().any(|a| a.is_empty()) {
            return None;
        }
        Some(questions.iter().zip(said).map(|(q, a)| (q.text.clone(), a)).collect())
    }
}

/// `list` is the list under a `/` open in the own words of one of its questions, with that question.
pub fn card(
    ix: usize,
    ask: &Ask,
    draft: Option<&Draft>,
    mut list: Option<(usize, AnyElement)>,
    cwd: &Path,
    cx: &mut Context<SessionView>,
) -> AnyElement {
    let open = ask.answered.is_none();
    // Questions answered: the answers alone, the questions have done their work.
    if let (AskKind::Questions(questions), Some(said)) = (&ask.kind, &ask.answered) {
        return answers_only(ix, questions, &ask.input, said, cx);
    }
    let id = ask.request_id.clone();
    let mut card = div()
        .flex()
        .flex_col()
        .gap_3()
        .p_4()
        .rounded_lg()
        .border_1()
        .border_color(if open { look::state(look::Stand::asked(&ask.kind), cx) } else { cx.theme().border })
        // Written on: the same red as "Needs answer", only stronger.
        .when(open && outlined(ask, draft, cx), |d| d.border_2())
        .bg(cx.theme().background);
    card = match &ask.kind {
        AskKind::Questions(questions) => card
            .children(questions.iter().enumerate().map(|(q, question)| {
                let draft = open.then_some(draft).flatten();
                match draft {
                    // Several questions: the one being answered is open, the others are a line each.
                    Some(d) if questions.len() > 1 && d.question() != q => {
                        summary(ix, q, question, questions.len(), &id, d, cx)
                    }
                    _ => {
                        let list = list.take_if(|(at, _)| *at == q).map(|(_, list)| list);
                        let next = draft.and_then(|d| d.next_missing(questions, q, cx));
                        question_block(ix, q, question, questions.len(), next, &id, draft, list, cx)
                    }
                }
            }))
            .when(open && draft.is_some(), |d| {
                d.child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child("↑↓ to move, Enter to choose — or click"),
                )
            }),
        AskKind::Plan(plan) => card.child(
            crate::session_view::with_code_actions(TextView::markdown(("plan", ix), crate::session_view::linkified(plan, cwd, cx)), cwd)
                .selectable(true)
                .on_link_click(crate::session_view::follow(cwd.to_path_buf())),
        ),
        AskKind::Permission { tool, about, detail } => card
            .child(div().font_weight(FontWeight::SEMIBOLD).child(format!("Claude wants to use {tool}")))
            .when(!about.is_empty(), |d| d.child(div().child(about.clone())))
            .child(
                div()
                    .id(("detail", ix))
                    .max_h(px(320.))
                    .overflow_y_scroll()
                    .p_3()
                    .rounded_md()
                    .bg(cx.theme().muted)
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_sm()
                    .child(detail.clone()),
            ),
    };
    let Some(draft) = draft.filter(|_| open) else {
        let said = ask.answered.clone().unwrap_or_default();
        return card.child(div().text_color(cx.theme().muted_foreground).child(format!("→ {said}"))).into_any_element();
    };
    // A plan is long: its buttons stay in sight, over the message box. See `pinned`.
    if matches!(ask.kind, AskKind::Plan(_)) {
        return card.into_any_element();
    }
    // Answer is there only once every question has its answer.
    if let AskKind::Questions(questions) = &ask.kind
        && draft.answers(questions, cx).is_none()
    {
        return card.into_any_element();
    }
    card.child(actions(ix, ask, draft, &id, cx)).into_any_element()
}

/// A card of questions once it has its answers: one line for each, and nothing else.
fn answers_only(ix: usize, questions: &[Question], input: &serde_json::Value, said: &str, cx: &App) -> AnyElement {
    let lines: Vec<String> = match input["answers"].as_object() {
        Some(kept) => questions.iter().filter_map(|q| kept.get(&q.text).and_then(|a| a.as_str()).map(str::to_string)).collect(),
        None => said.split(" · ").map(str::to_string).collect(),
    };
    div()
        .id(("answered", ix))
        .test_support()
        .flex()
        .flex_col()
        .gap_1()
        .px_4()
        .py_2()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border)
        .children(lines.into_iter().filter(|l| !l.trim().is_empty()).map(|line| {
            div().flex().gap_2().child(div().flex_none().text_color(cx.theme().muted_foreground).child("→")).child(div().min_w_0().flex_1().child(line))
        }))
        .into_any_element()
}

/// What stays in sight over the message box while a card waits: a plan's answers, or the question
/// with a way back to the card, and Answer on the left once every question has its answer. It stays whatever else is written,
/// until the card has its answer or Claude takes it back.
pub fn pinned(ix: usize, ask: &Ask, draft: &Draft, cx: &mut Context<SessionView>) -> Option<AnyElement> {
    if ask.answered.is_some() {
        return None;
    }
    match &ask.kind {
        AskKind::Plan(_) => Some(actions(ix, ask, draft, &ask.request_id, cx)),
        AskKind::Questions(questions) => {
            let q = draft.question();
            let text = questions.get(q).map(|q| q.text.clone()).unwrap_or_default();
            let count = if questions.len() > 1 { format!("{}/{} ", q + 1, questions.len()) } else { String::new() };
            let id = ask.request_id.clone();
            let ready = draft.answers(questions, cx).is_some();
            let answer = ask.request_id.clone();
            Some(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .when(ready, |d| {
                        d.child(
                            Button::new(("pinned-answer", ix))
                                .label("Answer")
                                .primary()
                                .on_click(cx.listener(move |this, _, window, cx| this.answer(&answer, window, cx))),
                        )
                    })
                    .child(div().min_w_0().flex_1().truncate().child(format!("Claude asks: {count}{text}")))
                    .child(
                        Button::new(("show-question", ix))
                            .label("Show")
                            .small()
                            .ghost()
                            .on_click(cx.listener(move |this, _, window, cx| this.go_to_question(&id, q, window, cx))),
                    )
                    .into_any_element(),
            )
        }
        AskKind::Permission { .. } => None,
    }
}

/// A card a person has written on: the yellow of what they write goes round it.
pub fn outlined(ask: &Ask, draft: Option<&Draft>, cx: &App) -> bool {
    matches!(ask.kind, AskKind::Questions(_)) && draft.is_some_and(|d| d.own_words(cx))
}

/// A question that is not the one being answered, in a line: what it asks and what it got.
fn summary(ix: usize, q: usize, question: &Question, count: usize, id: &str, draft: &Draft, cx: &mut Context<SessionView>) -> Div {
    let picked: Vec<&str> = draft.picked[q].iter().map(|c| question.choices[*c].label.as_str()).collect();
    let own = draft.written(q, cx);
    let mut said = picked.join(", ");
    if !own.is_empty() {
        // On one line, however many were written.
        let own = own.split_whitespace().collect::<Vec<_>>().join(" ");
        said = if said.is_empty() { own } else { format!("{said} — {own}") };
    }
    let muted = cx.theme().muted_foreground;
    let id = id.to_string();
    div().child(
        div()
            .id(SharedString::from(format!("question-{ix}-{q}")))
            .role(Role::Button)
            .aria_label(question.text.clone())
            .test_support()
            .flex()
            .gap_3()
            .px_3()
            .py_2()
            .rounded_md()
            .cursor_pointer()
            .hover(|s| s.bg(cx.theme().accent))
            .child(div().flex_none().text_sm().text_color(muted).child(format!("{}/{count}", q + 1)))
            .child(div().flex_1().min_w_0().truncate().child(question.text.clone()))
            // Never past the edge of the card: a long answer is cut, and a click shows it whole.
            .child(div().flex_shrink_0().max_w(relative(0.6)).truncate().text_color(if said.is_empty() { muted } else { cx.theme().foreground }).child(
                if said.is_empty() { "—".to_string() } else { said },
            ))
            .on_click(cx.listener(move |this, _, window, cx| this.go_to_question(&id, q, window, cx))),
    )
}

fn question_block(
    ix: usize,
    q: usize,
    question: &Question,
    count: usize,
    next: Option<usize>,
    id: &str,
    draft: Option<&Draft>,
    list: Option<AnyElement>,
    cx: &mut Context<SessionView>,
) -> Div {
    let muted = cx.theme().muted_foreground;
    let title = if count > 1 { format!("{}/{count}  {}", q + 1, question.text) } else { question.text.clone() };
    let mut block = div().flex().flex_col().gap_2().child(
        // The question goes on over as many lines as it needs, the hint stays on its right.
        div().flex().items_baseline().gap_3().child(div().flex_1().min_w_0().font_weight(FontWeight::SEMIBOLD).child(title)).child(
            div().flex_none().text_sm().text_color(muted).child(if question.many { "pick as many as you like" } else { "pick one" }),
        ),
    );
    let Some(draft) = draft else { return block };
    let here = |c: usize| draft.at == (q, c);
    for (c, choice) in question.choices.iter().enumerate() {
        let (id, many) = (id.to_string(), question.many);
        let picked = draft.picked[q].contains(&c);
        // A round mark for one of them, a square one for as many as you like.
        let mark = match (question.many, picked) {
            (false, false) => "○",
            (false, true) => "●",
            (true, false) => "☐",
            (true, true) => "☑",
        };
        block = block.child(
            div()
                .id(SharedString::from(format!("choice-{ix}-{q}-{c}")))
                .role(Role::Button)
                .aria_label(choice.label.clone())
                .test_support()
                .flex()
                .gap_3()
                .p_3()
                .rounded_md()
                .border_1()
                .cursor_pointer()
                .border_color(if here(c) { cx.theme().link } else { cx.theme().border })
                .when(picked, |d| d.bg(look::note(cx)))
                .when(!picked && here(c), |d| d.bg(cx.theme().accent))
                .when(!picked, |d| d.hover(|s| s.bg(cx.theme().accent)))
                .child(div().flex_none().text_color(if picked { cx.theme().foreground } else { muted }).child(mark))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(div().font_weight(FontWeight::MEDIUM).child(choice.label.clone()))
                        .when(!choice.description.is_empty(), |d| {
                            d.child(div().text_sm().text_color(muted).child(choice.description.clone()))
                        }),
                )
                .on_click(cx.listener(move |this, _, window, cx| this.pick(&id, q, c, many, window, cx))),
        );
    }
    let own = here(question.choices.len());
    let block = block.child(
        div()
            .rounded_md()
            .border_1()
            .border_color(if own { cx.theme().link } else { gpui_kit::transparent_black() })
            .child(words_box(&draft.written[q], q, Some(draft.drawn[q].clone()), list, cx)),
    );
    // With many answers allowed a click cannot mean "done": this does.
    if let Some(next) = next.filter(|_| question.many) {
        let id = id.to_string();
        return block.child(
            // As wide as its words, like Answer: a button, not one more line to choose.
            div().flex().child(
                Button::new(SharedString::from(format!("next-{ix}-{q}")))
                    .label("Next question  →")
                    .primary()
                    .on_click(cx.listener(move |this, _, window, cx| this.go_to_question(&id, next, window, cx))),
            ),
        );
    }
    block
}

fn actions(ix: usize, ask: &Ask, draft: &Draft, id: &str, cx: &mut Context<SessionView>) -> AnyElement {
    let row = div().flex().flex_wrap().items_center().gap_2();
    let own = |id: &str| id.to_string();
    match &ask.kind {
        AskKind::Questions(questions) => {
            let here = draft.at.0 >= questions.len();
            let id = own(id);
            row.child(
                div()
                    .rounded_md()
                    .border_2()
                    .border_color(if here { cx.theme().link } else { gpui_kit::transparent_black() })
                    .child(
                        Button::new(("answer", ix))
                            .label("Answer")
                            .primary()
                            .on_click(cx.listener(move |this, _, window, cx| this.answer(&id, window, cx))),
                    ),
            )
            .into_any_element()
        }
        AskKind::Plan(_) => {
            let go = |key: &'static str, label: &'static str, mode: Mode, cx: &mut Context<SessionView>| {
                let id = own(id);
                Button::new((key, ix))
                    .label(label)
                    .on_click(cx.listener(move |this, _, window, cx| this.approve_plan(&id, mode, window, cx)))
            };
            row.child(go("go-free", "Go, don't ask", Mode::Free, cx).primary())
                .child(go("go-edits", "Go, edits allowed", Mode::Edits, cx))
                .child(go("go-ask", "Go, ask me each time", Mode::Ask, cx))
                .child(div().text_color(cx.theme().muted_foreground).child("or write below what should change"))
                .into_any_element()
        }
        AskKind::Permission { .. } => {
            let (once, always, no) = (own(id), own(id), own(id));
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    row.child(
                        Button::new(("allow", ix))
                            .label("Allow")
                            .primary()
                            .on_click(cx.listener(move |this, _, window, cx| this.approve(&once, false, window, cx))),
                    )
                    .when(ask.remember.is_some(), |d| {
                        d.child(
                            Button::new(("always", ix)).label("Allow from now on").on_click(
                                cx.listener(move |this, _, window, cx| this.approve(&always, true, window, cx)),
                            ),
                        )
                    }),
                )
                .child(written_no(&draft.written[0], ("no", ix), "No", no, cx))
                .into_any_element()
        }
    }
}

/// A box for one's own words on a card: pictures and files can be pasted in it or dropped on it, as
/// in the message box.
/// Where it is drawn is kept in `drawn`, and `list` — the list under a `/` written in it — is placed
/// from there.
fn words_box(
    input: &Entity<TextareaState>,
    n: usize,
    drawn: Option<Rc<Cell<Bounds<Pixels>>>>,
    list: Option<AnyElement>,
    cx: &mut Context<SessionView>,
) -> impl IntoElement + use<> {
    let (view, words, under) = (cx.weak_entity(), input.clone(), input.clone());
    let (family, size) = look::body(cx);
    div()
        .id(("own-words", n))
        .test_support()
        .relative()
        .w_full()
        .when_some(drawn, |d, drawn| d.child(canvas(move |bounds, _, _| drawn.set(bounds), |_, _, _, _| {}).absolute().top_0().left_0().size_full()))
        .on_drop(cx.listener(move |this, paths: &ExternalPaths, window, cx| this.dropped_in_words(under.clone(), paths, window, cx)))
        .child(Textarea::new(input).font_family(family).text_size(size).on_paste(move |item, window, cx| {
            view.update(cx, |this, cx| this.paste_in_words(words.clone(), item, window, cx)).unwrap_or(false)
        }))
        .children(list)
}

fn written_no(
    input: &Entity<TextareaState>,
    key: (&'static str, usize),
    label: &'static str,
    id: String,
    cx: &mut Context<SessionView>,
) -> Div {
    div().flex().items_end().gap_2().child(div().flex_1().child(words_box(input, 0, None, None, cx))).child(
        Button::new(key).label(label).on_click(cx.listener(move |this, _, window, cx| this.reject(&id, window, cx))),
    )
}
