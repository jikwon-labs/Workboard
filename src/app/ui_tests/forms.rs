// Click tests for the Forms pages: the hub's sidebar and table, the
// templates, the icon picker, the question editor, filling a form out and
// its Answers.

use super::*;
use crate::app::more::FormTab;

fn form(h: &Ui1, id: u64) -> Form {
    h.app
        .data
        .extra
        .forms
        .iter()
        .find(|f| f.id == id)
        .cloned()
        .expect("the form is there")
}

fn form_named(h: &Ui1, name: &str) -> u64 {
    h.app
        .data
        .extra
        .forms
        .iter()
        .find(|f| f.name == name)
        .map(|f| f.id)
        .expect("a form with that name")
}

fn open_forms(h: &mut Ui1) {
    h.click("Rail More");
    h.click("Forms");
}

/// A form just made is in the sidebar while it is open, the toast says
/// where it went, and the table shows it (marked) once back on the list.
#[test]
fn a_new_form_is_listed_at_once() {
    let mut h = Ui1::new();
    open_forms(&mut h);
    h.click("New form");
    let fid = h.app.form.open.expect("the new form opens");
    let name = form(&h, fid).name;
    assert!(
        h.has(&format!("Open form {}", name)),
        "the sidebar lists it while it is open"
    );
    assert!(h.app.toast.as_ref().is_some_and(|(m, _)| m.contains(&name)));
    assert!(form(&h, fid).updated > 0);
    h.click("Back to all forms");
    assert!(h.app.form.open.is_none());
    assert!(h.has(&format!("Form {}", name)), "and the table");
    assert!(!h.painted_text("Just made").is_empty());
    // a row opens its form; its Fill out opens that tab
    h.click(&format!("Fill out {}", name));
    assert_eq!(h.app.form.open, Some(fid));
    assert_eq!(h.app.form.tab, FormTab::Fill);
}

/// All / My / Favorites narrow the table, and the sidebar's search narrows
/// both the sidebar and the table.
#[test]
fn form_filters_and_search() {
    let mut h = Ui1::new();
    open_forms(&mut h);
    h.app.new_form_from(Some(0));
    h.app.new_form_from(Some(4));
    let fb = form_named(&h, "Feedback Form");
    let it = form_named(&h, "IT Requests");
    let other = h
        .app
        .data
        .members
        .iter()
        .find(|m| m.id != h.app.data.me)
        .map(|m| m.id)
        .expect("a teammate");
    h.app
        .data
        .extra
        .forms
        .iter_mut()
        .find(|f| f.id == it)
        .unwrap()
        .owner = other;
    h.app.form.open = None;
    h.settle();
    assert!(h.has("Form Feedback Form") && h.has("Form IT Requests"));
    h.click("My forms");
    assert!(h.has("Form Feedback Form") && !h.has("Form IT Requests"));
    h.click("Favorites");
    assert!(!h.has("Form Feedback Form"));
    h.click("All forms");
    h.click(&format!("Star form:{}", fb));
    h.click("Favorites");
    assert!(h.has("Form Feedback Form") && !h.has("Form IT Requests"));
    h.click("All forms");
    h.click("Find a form");
    h.type_text("IT");
    h.settle();
    assert!(h.has("Open form IT Requests") && !h.has("Open form Feedback Form"));
    assert!(h.has("Form IT Requests") && !h.has("Form Feedback Form"));
}

/// A template makes a form with its questions and tile; the icon picker,
/// from the editor or the table, changes the tile's colour and icon.
#[test]
fn template_and_icon_picker() {
    let mut h = Ui1::new();
    open_forms(&mut h);
    h.click("IT Requests");
    let fid = h.app.form.open.expect("the form opens");
    let f = form(&h, fid);
    assert_eq!((f.icon.as_str(), f.color.as_str()), ("settings", "blue"));
    assert_eq!(f.fields.len(), 3);
    h.click("Change icon");
    h.click("Color teal");
    h.click("Icon heart");
    let f = form(&h, fid);
    assert_eq!((f.icon.as_str(), f.color.as_str()), ("heart", "teal"));
    h.key(egui::Key::Escape);
    h.click("Back to all forms");
    h.click("Change icon IT Requests");
    h.click("Icon bolt");
    assert_eq!(form(&h, fid).icon, "bolt");
    assert_eq!(h.app.form.open, None, "the tile doesn't open the form");
}

/// Add question offers every kind but those a form has one of when one is
/// there already; a question's kind changes from its own menu.
#[test]
fn question_kinds_from_the_menus() {
    let mut h = Ui1::new();
    h.app.new_form();
    h.settle();
    let fid = h.app.form.open.unwrap();
    h.click("Add question");
    assert!(
        !h.painted_text("In use").is_empty(),
        "a second task name is not offered"
    );
    h.click("Kind Due date");
    let f = form(&h, fid);
    assert_eq!(f.fields.len(), 3);
    assert_eq!(f.fields[2].map, "due");
    h.click("Question 2 kind");
    h.click("Kind Dropdown");
    assert_eq!(form(&h, fid).fields[1].map, "dropdown");
}

/// A dropdown's choices are typed in: Enter adds them (several at once
/// split at commas), a repeat is refused with a line saying so, × removes one.
#[test]
fn dropdown_choices_are_typed_in() {
    let mut h = Ui1::new();
    h.app.new_form();
    h.settle();
    let fid = h.app.form.open.unwrap();
    h.click("Question 2 kind");
    h.click("Kind Dropdown");
    h.click("Add choice 2");
    h.type_text("Red, Blue");
    h.key(egui::Key::Enter);
    assert_eq!(form(&h, fid).fields[1].options, ["Red", "Blue"]);
    // the field stays for the next one
    h.type_text("Red");
    h.key(egui::Key::Enter);
    assert_eq!(form(&h, fid).fields[1].options.len(), 2);
    assert!(!h.painted_text("\"Red\" is already a choice.").is_empty());
    h.click("Remove choice Blue");
    assert_eq!(form(&h, fid).fields[1].options, ["Red"]);
}

/// A question dragged by its handle goes where it is dropped; its menu
/// copies and deletes it.
#[test]
fn questions_drag_copy_and_delete() {
    let mut h = Ui1::new();
    h.app.new_form();
    h.settle();
    let fid = h.app.form.open.unwrap();
    h.drag("Drag question 2", "Drag question 1");
    assert_eq!(form(&h, fid).fields[0].label, "Details");
    h.click("Question 2 menu");
    h.click("Duplicate question 2");
    let f = form(&h, fid);
    assert_eq!(f.fields.len(), 3);
    assert_eq!(f.fields[2].label, "Title");
    assert_eq!(
        f.fields[2].map, "text",
        "a copy of the task name question becomes short text"
    );
    h.click("Question 3 menu");
    h.click("Delete question 3");
    assert_eq!(form(&h, fid).fields.len(), 2);
}

/// Submit with a required question left empty says so under that question;
/// answered, it makes a task that the form's Answers tab lists, as it does
/// an answer from before tasks kept their form.
#[test]
fn fill_out_and_see_the_answers() {
    let mut h = Ui1::new();
    open_forms(&mut h);
    h.click("IT Requests");
    let fid = h.app.form.open.unwrap();
    h.click("Required 1");
    h.click("Fill out");
    let n = h.app.data.tasks.len();
    h.click("Submit");
    assert_eq!(h.app.data.tasks.len(), n);
    assert_eq!(h.app.sweep.forms.error_at, Some(0));
    assert!(!h.painted_text("Please answer \"Issue\".").is_empty());
    h.click("Answer 1");
    h.type_text("Printer jams");
    h.click("Answer 2 High");
    h.click("Submit");
    let t = task_named(&h, "Printer jams").clone();
    assert_eq!(t.form, Some(fid));
    assert_eq!(t.priority, 2);
    assert_eq!(h.app.sweep.forms.error_at, None);
    h.click("Answers");
    assert!(h.has("Answer task Printer jams"));
    let list = form(&h, fid).list_id;
    h.app.pending.log = Some("submitted the form IT Requests".into());
    h.app.apply(Action::Add {
        list,
        name: "Older answer".into(),
        status: None,
        priority: 0,
        assignees: vec![],
        due: None,
        parent: None,
        open: false,
    });
    h.settle();
    assert!(h.has("Answer task Older answer"));
    h.click("Answer task Printer jams");
    assert_eq!(h.app.open_task, Some(t.id));
}

/// A form with no List says so in the table; the warning opens the form,
/// where the List is picked.
#[test]
fn a_form_without_a_list_gets_one() {
    let mut h = Ui1::new();
    open_forms(&mut h);
    h.app.new_form();
    let fid = h.app.form.open.unwrap();
    let name = form(&h, fid).name;
    h.app
        .data
        .extra
        .forms
        .iter_mut()
        .find(|f| f.id == fid)
        .unwrap()
        .list_id = 0;
    h.app.form.open = None;
    h.settle();
    h.click(&format!("Choose a List for {}", name));
    assert_eq!(h.app.form.open, Some(fid));
    let (list, path) = h.app.all_list_paths()[0].clone();
    h.click("Pick the List for new tasks");
    h.click(&path);
    assert_eq!(form(&h, fid).list_id, list);
}

/// On a team server a plain member's form doesn't send answers to their
/// Personal List: the server would put the form back on the team's List
/// (admins would no longer see it, `keep_visible`). An admin may.
#[test]
fn a_plain_members_form_picks_no_personal_list() {
    let mut h = Ui1::new();
    h.app.data.extra.shared = Some(crate::sync::SharedCfg {
        folder: String::new(),
        device: "dev1".into(),
        tag: 5,
        server: Some("127.0.0.1:1".into()),
    });
    h.app.sync_rt.role = Some(wb_net::Role::Member);
    h.app.create_personal_list();
    open_forms(&mut h);
    h.app.new_form();
    h.settle();
    h.click("Pick the List for new tasks");
    assert!(h.has("Team Space / Projects / Marketing"));
    assert!(!h.has("Personal / Personal List"), "not offered");
    h.key(egui::Key::Escape);
    h.app.sync_rt.role = Some(wb_net::Role::Admin);
    h.settle();
    h.click("Pick the List for new tasks");
    assert!(h.has("Personal / Personal List"));
}

/// The hubs share one filter value (Docs' Archived is 6, a team's page 9).
/// Coming back to Forms from another hub other than by its own button (a
/// search result, Back) starts on All forms, not on whatever the other
/// hub's filter would mean here (Favorites, empty).
#[test]
fn forms_dont_take_another_hubs_filter() {
    let mut h = Ui1::new();
    open_forms(&mut h);
    h.click("Feedback Form");
    h.click("Back to all forms");
    assert!(h.has("Form Feedback Form"));
    // Docs' Archived, then the form from the search
    h.click("Rail More");
    h.click("Docs");
    h.click("Archived");
    assert_eq!(h.app.section, Section::Docs);
    h.click("Search");
    h.type_text("Feedback");
    h.click("Feedback Form");
    assert_eq!(h.app.section, Section::Forms);
    h.click("Back to all forms");
    assert!(h.has("Form Feedback Form"), "All forms, not Favorites");
    assert!(!h.painted_text("All forms").is_empty());
    // and with Back
    h.click("Rail More");
    h.click("Docs");
    h.click("Archived");
    h.click("Go back");
    assert_eq!(h.app.section, Section::Forms);
    assert!(h.has("Form Feedback Form"), "All forms after Back too");
    // the hub's own filter still holds while it is shown
    h.click("Favorites");
    assert!(!h.has("Form Feedback Form"));
    // and Back to Docs finds Archived again; Docs from More starts afresh
    h.click("All forms");
    h.click("Rail More");
    h.click("Docs");
    h.click("Archived");
    let docs_archived = h.app.hub.docs;
    h.click("Search");
    h.type_text("Feedback");
    h.click("Feedback Form");
    assert_eq!(h.app.section, Section::Forms);
    h.click("Go back");
    assert_eq!(h.app.section, Section::Docs);
    assert_eq!(h.app.hub.docs, docs_archived, "Docs is on Archived again");
    h.click("Rail More");
    h.click("Forms");
    h.click("Rail More");
    h.click("Docs");
    assert_eq!(h.app.hub.docs, DocFilter::All, "opened afresh from More");
}

/// A blank form (Title, Details) open on its Edit tab, the pointer on the
/// window as it is for a person (the harness drops a first click otherwise).
fn blank_form(h: &mut Ui1) -> u64 {
    h.app.new_form();
    h.settle();
    h.hover(pos2(700.0, 450.0));
    h.app.form.open.expect("the new form opens")
}

/// Answers typed on Fill out stay with their question when the questions
/// change on Edit: moved up, deleted. Before, they stayed at their place in
/// the list, so the task name went into the description and the other way.
#[test]
fn answers_stay_with_their_question_when_questions_move() {
    let mut h = Ui1::new();
    let fid = blank_form(&mut h);
    h.click("Fill out");
    h.click("Answer 1");
    h.type_text("Desk lamp");
    h.click("Answer 2");
    h.type_text("Flickers at night");
    h.click("Edit");
    h.click("Question 2 menu");
    h.click("Move question 2 up");
    assert_eq!(form(&h, fid).fields[0].map, "description");
    h.click("Fill out");
    h.click("Submit");
    let t = task_named(&h, "Desk lamp");
    assert_eq!(t.description, "Flickers at night");
    // deleting the first question (now Details) leaves the name's answer
    // with the name question
    h.click("Answer 1");
    h.type_text("Too dim");
    h.click("Answer 2");
    h.type_text("Lamp two");
    h.click("Edit");
    h.click("Question 1 menu");
    h.click("Delete question 1");
    assert_eq!(form(&h, fid).fields.len(), 1);
    h.click("Fill out");
    h.click("Submit");
    assert_eq!(task_named(&h, "Lamp two").description, "");
    assert!(!h.app.data.tasks.iter().any(|t| t.name == "Too dim"));
}

/// The same when a teammate turns the questions around while this person
/// is filling the form out.
#[test]
fn answers_stay_with_their_question_when_a_teammate_moves_it() {
    let mut h = Ui1::new();
    let fid = blank_form(&mut h);
    h.click("Fill out");
    h.click("Answer 1");
    h.type_text("Chair");
    h.click("Answer 2");
    h.type_text("Wobbly leg");
    let f = h
        .app
        .data
        .extra
        .forms
        .iter_mut()
        .find(|f| f.id == fid)
        .unwrap();
    f.fields.reverse();
    h.settle();
    h.click("Submit");
    assert_eq!(task_named(&h, "Chair").description, "Wobbly leg");
}

/// A question renamed to read like another one (or passing through that
/// while its text is typed) keeps its own answer, and the other keeps its.
#[test]
fn answers_stay_put_when_a_question_is_renamed_like_another() {
    let mut h = Ui1::new();
    let fid = blank_form(&mut h);
    h.click("Question 1 kind");
    h.click("Kind Short text");
    h.click("Question 2 kind");
    h.click("Kind Short text");
    h.click("Fill out");
    h.click("Answer 1");
    h.type_text("555");
    h.click("Answer 2");
    h.type_text("hello");
    h.click("Edit");
    h.click("Question 1");
    h.key_with(egui::Key::A, egui::Modifiers::COMMAND);
    h.type_text("Details");
    assert_eq!(form(&h, fid).fields[0].label, "Details");
    h.click("Fill out");
    assert_eq!(h.app.form.fill.get(&0).map(String::as_str), Some("555"));
    assert_eq!(h.app.form.fill.get(&1).map(String::as_str), Some("hello"));
}

/// A question's kind changed on Edit drops what was typed for it (a
/// checkbox doesn't show the old text but would have sent it); a problem
/// found on Submit moves with its question.
#[test]
fn a_kind_change_drops_the_answer_and_the_problem_moves_along() {
    let mut h = Ui1::new();
    let fid = blank_form(&mut h);
    h.click("Fill out");
    h.click("Answer 2");
    h.type_text("hello");
    h.click("Edit");
    h.click("Question 2 kind");
    h.click("Kind Checkbox");
    assert_eq!(form(&h, fid).fields[1].map, "checkbox");
    h.click("Fill out");
    h.click("Answer 1");
    h.type_text("Checked nothing");
    h.click("Submit");
    assert_eq!(task_named(&h, "Checked nothing").description, "");
    // the problem with the first question, which then moves down
    h.click("Edit");
    h.click("Required 1");
    h.click("Fill out");
    h.click("Submit");
    assert_eq!(h.app.sweep.forms.error_at, Some(0));
    h.click("Edit");
    h.click("Question 1 menu");
    h.click("Move question 1 down");
    h.click("Fill out");
    assert_eq!(h.app.sweep.forms.error_at, Some(1), "still under Title");
    assert!(!h.painted_text("Please answer \"Title\".").is_empty());
    // answered, it goes away
    h.click("Answer 2");
    h.type_text("Lamp");
    h.click("Submit");
    assert_eq!(h.app.sweep.forms.error_at, None);
    assert!(h.painted_text("Please answer \"Title\".").is_empty());
}

/// A choice picked on Fill out and then removed on Edit is no longer the
/// answer: the dropdown asks again, and Submit doesn't send it.
#[test]
fn a_removed_choice_is_no_longer_the_answer() {
    let mut h = Ui1::new();
    let fid = blank_form(&mut h);
    h.click("Question 2 kind");
    h.click("Kind Dropdown");
    h.click("Add choice 2");
    h.type_text("Red, Blue");
    h.key(egui::Key::Enter);
    h.click("Fill out");
    h.click("Answer 1");
    h.type_text("Paint the wall");
    h.click("Answer 2");
    h.click("Choice Blue");
    assert_eq!(h.app.form.fill.get(&1).map(String::as_str), Some("Blue"));
    h.click("Edit");
    h.click("Remove choice Blue");
    assert_eq!(form(&h, fid).fields[1].options, ["Red"]);
    h.click("Fill out");
    assert!(
        !h.painted_text("Choose").is_empty(),
        "the dropdown asks again"
    );
    h.click("Submit");
    assert_eq!(task_named(&h, "Paint the wall").description, "");
}

/// A submit with the name question left empty names the task after the
/// form in the language of the person submitting, like any new task.
#[test]
fn an_unnamed_answer_is_named_in_the_interface_language() {
    let mut h = Ui1::new();
    crate::i18n::set_lang(crate::i18n::Lang::Ko);
    blank_form(&mut h);
    h.click("Fill out");
    h.click("Submit");
    let name = h.app.data.tasks.last().map(|t| t.name.clone());
    crate::i18n::set_lang(crate::i18n::Lang::En);
    assert_eq!(name.as_deref(), Some("새 양식 답변"));
    // someone using it in English (the form keeps the name it was made with)
    h.click("Submit");
    assert_eq!(
        h.app.data.tasks.last().map(|t| t.name.as_str()),
        Some("새 양식 submission")
    );
}

/// A ticked Checkbox question goes into the task description as the box
/// read on the screen it was ticked on: 예 in Korean, not Yes.
#[test]
fn a_ticked_checkbox_is_written_in_the_interface_language() {
    let mut h = Ui1::new();
    crate::i18n::set_lang(crate::i18n::Lang::Ko);
    blank_form(&mut h);
    h.click("Question 2 kind");
    h.click("Kind Checkbox");
    h.click("Fill out");
    h.click("Answer 1");
    h.type_text("Agreed");
    h.click("Answer 2");
    h.click("Submit");
    let d = task_named(&h, "Agreed").description.clone();
    crate::i18n::set_lang(crate::i18n::Lang::En);
    assert_eq!(d, "자세한 내용: 예");
}

/// A form whose name was cleared shows as "Untitled form" in the sidebar,
/// the table and its header (as an unnamed doc shows "Untitled"), not as
/// an empty row nobody can tell apart.
#[test]
fn a_form_without_a_name_shows_as_untitled() {
    let mut h = Ui1::new();
    let fid = blank_form(&mut h);
    h.click("Form name");
    h.key_with(egui::Key::A, egui::Modifiers::COMMAND);
    h.key(egui::Key::Backspace);
    h.settle();
    assert_eq!(form(&h, fid).name, "");
    assert!(h.has("Open form Untitled form"), "the sidebar");
    assert!(
        h.painted_text("Untitled form").len() >= 2,
        "the sidebar and the header"
    );
    h.click("Back to all forms");
    assert!(h.has("Form Untitled form"), "the table");
    h.click("Find a form");
    h.type_text("untitled");
    assert!(h.has("Form Untitled form"), "found by what it shows");
}

/// Counts read right with one: "1 form", "1 answer", as "1 member" does.
#[test]
fn one_form_and_one_answer_are_counted_in_the_singular() {
    let mut h = Ui1::new();
    open_forms(&mut h);
    h.click("IT Requests");
    h.click("Fill out");
    h.click("Answer 1");
    h.type_text("Screen flickers");
    h.click("Submit");
    h.click("Answers");
    assert!(!h.painted_text("1 answer").is_empty());
    assert!(h.painted_text("1 answers").is_empty());
    h.click("Back to all forms");
    assert!(!h.painted_text("1 form").is_empty());
    assert!(h.painted_text("1 forms").is_empty());
}

/// A dropdown question with no choices yet: the editor says so, its menu on
/// Fill out says so instead of opening empty, and, as nobody can answer it,
/// it doesn't stop Submit even when it is required.
#[test]
fn a_dropdown_without_choices_says_so_and_doesnt_block_submit() {
    let mut h = Ui1::new();
    blank_form(&mut h);
    h.click("Question 2 kind");
    h.click("Kind Dropdown");
    h.click("Required 2");
    assert!(!h
        .painted_text("No choices yet. People filling the form out can't pick anything.")
        .is_empty());
    h.click("Fill out");
    h.click("Answer 2");
    assert!(!h.painted_text("No choices yet").is_empty());
    h.key(egui::Key::Escape);
    h.click("Answer 1");
    h.type_text("Nothing to pick");
    h.click("Submit");
    assert_eq!(h.app.sweep.forms.error_at, None);
    task_named(&h, "Nothing to pick");
}

/// Presses Delete in the "Delete the form?" dialog (its title and the
/// dialog are named Delete too: the button is the lowest small one).
fn confirm_delete(h: &mut Ui1) {
    let at = h
        .tree
        .iter()
        .filter(|(n, r)| n == "Delete" && r.height() < 40.0)
        .map(|(_, r)| r.center())
        .max_by(|a, b| a.y.total_cmp(&b.y))
        .expect("the dialog's Delete button");
    h.click_at(at);
}

/// Hands this app's changes to the team server.
fn send(h: &mut Ui1) {
    h.app.sync_note_change();
    h.app.write_shared();
}

/// Takes in what the team server sends until `cond` holds, then draws.
fn receive(h: &mut Ui1, what: &str, cond: impl Fn(&App) -> bool) {
    crate::app::tests::net_until(&mut h.app, what, cond);
    h.settle();
}

/// Two people on a team server, each clicking in their own app: a form the
/// owner makes reaches the teammate, whose answer comes back to the owner's
/// Answers tab with a notice; a rename reaches the teammate; two edits at
/// once to different parts of one form both stay; a delete takes the form
/// the teammate has open back to the list; a form for the owner's Personal
/// space never reaches the teammate.
#[test]
fn forms_go_between_teammates_through_a_server() {
    let server = workboard_server::testing::TestServer::start();
    let addr = format!("127.0.0.1:{}", server.port);
    let mut a = Ui1::new();
    crate::app::tests::share_on(&mut a.app, &server);
    let code = crate::app::tests::invite_code_for_sam(&mut a.app, &server);
    a.settle();
    let mut b = Ui1::with_data(crate::app::tests::blank_as("Theirs", 1, "B"));
    b.app.connect_server(&addr, &code.to_lowercase()).unwrap();
    receive(&mut b, "B joined", |x| x.data.extra.shared.is_some());
    assert_eq!(b.app.data.me, 3);

    // the owner makes a form; the teammate finds it in the sidebar
    open_forms(&mut a);
    a.click("IT Requests");
    let fid = a.app.form.open.unwrap();
    a.app.notify_scan(); // (the first look only remembers what is there)
    send(&mut a);
    receive(&mut b, "the form at B", |x| {
        x.data.extra.forms.iter().any(|f| f.id == fid)
    });
    open_forms(&mut b);
    b.click("Open form IT Requests");
    assert_eq!(b.app.form.open, Some(fid));

    // the teammate answers; the owner sees the answer and is told
    b.click("Fill out");
    b.click("Answer 1");
    b.type_text("Printer jams");
    b.click("Answer 2 Urgent");
    b.click("Submit");
    send(&mut b);
    receive(&mut a, "B's answer at A", |x| {
        x.data
            .tasks
            .iter()
            .any(|t| t.form == Some(fid) && t.name == "Printer jams")
    });
    a.click("Answers");
    assert!(a.has("Answer task Printer jams"));
    assert!(!a.painted_text("1 answer").is_empty());
    a.app.notify_scan();
    assert!(
        a.app
            .notify_rt
            .sent
            .iter()
            .any(|n| n.title == "New answer to IT Requests"),
        "the owner is told: {:?}",
        a.app.notify_rt.sent
    );

    // a rename reaches the teammate
    a.click("Edit");
    a.click("Form name");
    a.key_with(egui::Key::A, egui::Modifiers::COMMAND);
    a.type_text("Help desk");
    send(&mut a);
    receive(&mut b, "the new name at B", |x| {
        x.data.extra.forms.iter().any(|f| f.name == "Help desk")
    });
    assert!(b.has("Open form Help desk"));

    // both change the form at once, different parts of it
    a.click("Form description");
    a.key_with(egui::Key::A, egui::Modifiers::COMMAND);
    a.type_text("Tell us what broke.");
    send(&mut a);
    b.click("Edit");
    b.click("Change icon");
    b.click("Icon heart");
    b.key(egui::Key::Escape);
    send(&mut b);
    let both = |x: &App| {
        x.data
            .extra
            .forms
            .iter()
            .any(|f| f.id == fid && f.icon == "heart" && f.description == "Tell us what broke.")
    };
    receive(&mut a, "both changes at A", both);
    receive(&mut b, "both changes at B", both);

    // the owner deletes it while the teammate has it open
    a.click("Back to all forms");
    a.click("Form menu Help desk");
    a.click("Delete form");
    confirm_delete(&mut a);
    assert!(a.app.data.extra.forms.iter().all(|f| f.id != fid));
    send(&mut a);
    receive(&mut b, "the delete at B", |x| {
        x.data.extra.forms.iter().all(|f| f.id != fid)
    });
    assert_eq!(b.app.form.open, None, "back to the list");
    assert!(!b.has("Open form Help desk"));
    assert!(
        b.app.data.tasks.iter().any(|t| t.name == "Printer jams"),
        "the tasks it made stay"
    );

    // a form for the owner's Personal space stays the owner's
    a.app.create_personal_list();
    a.settle();
    a.click("New form");
    let private = a.app.form.open.unwrap();
    a.click("Pick the List for new tasks");
    a.click("Personal / Personal List");
    send(&mut a);
    let list = a.app.data.first_list().unwrap();
    a.app.apply(Action::Add {
        list,
        name: "After the private form".into(),
        status: None,
        priority: 0,
        assignees: vec![],
        due: None,
        parent: None,
        open: false,
    });
    send(&mut a);
    receive(&mut b, "A's later task at B", |x| {
        x.data
            .tasks
            .iter()
            .any(|t| t.name == "After the private form")
    });
    assert!(b.app.data.extra.forms.iter().all(|f| f.id != private));
}

/// The Answers tab's filter belongs to the form it was picked on: another
/// form's Answers start on All, as its typed answers and problems start
/// empty.
#[test]
fn another_forms_answers_start_on_all() {
    let mut h = Ui1::new();
    open_forms(&mut h);
    for (tpl, answer) in [("Feedback Form", "Loved it"), ("IT Requests", "No wifi")] {
        h.click(tpl);
        h.click("Fill out");
        h.click("Answer 1");
        h.type_text(answer);
        h.click("Submit");
        h.click("Back to all forms");
    }
    h.click("Open form IT Requests");
    h.click("Answers");
    h.click("Done answers");
    assert!(!h.has("Answer task No wifi"), "not done yet");
    h.click("Open form Feedback Form");
    h.click("Answers");
    assert_eq!(h.app.sweep.forms.answers_filter, 0);
    assert!(h.has("Answer task Loved it"));
}

/// A form opened from the search opens on Edit, as from the sidebar or the
/// table, not on whichever tab the last form was left on.
#[test]
fn a_form_from_the_search_opens_on_edit() {
    let mut h = Ui1::new();
    open_forms(&mut h);
    h.click("Feedback Form");
    h.click("Back to all forms");
    h.click("IT Requests");
    h.click("Answers");
    h.click("Search");
    h.type_text("Feedback");
    h.click("Feedback Form");
    assert_eq!(h.app.form.open, Some(form_named(&h, "Feedback Form")));
    assert_eq!(h.app.form.tab, FormTab::Edit);
}

/// In the smallest window, with a long form name, the header's tabs stay
/// between the name (shortened) and the star, inside the window, in
/// English and in Korean.
#[test]
fn a_long_form_name_leaves_the_tabs_room_in_a_small_window() {
    for lang in [crate::i18n::Lang::En, crate::i18n::Lang::Ko] {
        let mut h = Ui1::sized(960.0, 560.0);
        crate::i18n::set_lang(lang);
        h.app.new_form_from(Some(4));
        let fid = h.app.form.open.unwrap();
        h.app.data.extra.forms[0].name =
            "A very long form name that goes on and on for quite a while".into();
        h.settle();
        let edit = h.rect("Edit");
        let answers = h.rect("Answers");
        let star = h.rect(&format!("Star form:{}", fid));
        let crumb = h.rect("Forms crumb");
        crate::i18n::set_lang(crate::i18n::Lang::En);
        assert!(
            answers.right() + 4.0 <= star.left(),
            "{lang:?}: the tabs end at {} and the star starts at {}",
            answers.right(),
            star.left()
        );
        assert!(answers.right() <= 960.0 && edit.left() > crumb.right());
    }
}

/// In the smallest window the editor's settings go under the questions
/// instead of beside them, so each question's Required switch and menu
/// stay on screen and work (beside them they were under the panel), and
/// the line saying where an answer goes doesn't run under the switch.
#[test]
fn the_editor_fits_the_smallest_window() {
    let mut h = Ui1::sized(960.0, 560.0);
    h.app.new_form_from(Some(4));
    h.settle();
    h.hover(pos2(600.0, 300.0));
    let fid = h.app.form.open.unwrap();
    let hint = h.painted_text("Saved as the priority: Urgent, High, Normal or Low");
    let req = h.rect("Required 2");
    assert!(
        hint.iter().all(|(r, _)| r.right() <= req.left()),
        "the hint ends at {:?}, the switch starts at {}",
        hint.iter().map(|x| x.0.right()).collect::<Vec<_>>(),
        req.left()
    );
    h.click("Required 2");
    assert!(form(&h, fid).fields[1].required);
    h.click("Question 1 menu");
    h.click("Duplicate question 1");
    assert_eq!(form(&h, fid).fields.len(), 4);
    // the settings are further down the same page
    h.click("Pick the List for new tasks");
    assert!(h.has(&h.app.all_list_paths()[0].1.clone()));
}

/// Form in a space's + menu ("Create in <space>") sends the form's answers
/// to a List of that space, as Doc there makes the doc in it: not to the
/// List shown at the time, which may be in another space (even a team one,
/// for a + on my Personal space).
#[test]
fn a_form_made_from_a_spaces_plus_goes_to_that_space() {
    let mut h = Ui1::new();
    h.hover(pos2(700.0, 450.0));
    let ideas = list_id(&h, "Ideas");
    let side = h.app.data.space_of_list(ideas).unwrap().id;
    assert_ne!(h.app.current_space(), Some(side), "somewhere else now");
    h.click("Create in Side Projects");
    h.click("Form");
    let fid = h.app.form.open.expect("the form opens");
    assert_eq!(h.app.section, Section::Forms);
    assert_eq!(
        h.app
            .data
            .space_of_list(form(&h, fid).list_id)
            .map(|s| s.id),
        Some(side)
    );
    assert_eq!(form(&h, fid).list_id, ideas);
    // the List being looked at, when it is in that space, rather than its first
    let marketing = list_id(&h, "Marketing");
    let team = h.app.data.space_of_list(marketing).unwrap().id;
    assert_ne!(
        h.app.data.lists_in(Location::Space(team)).unwrap()[0],
        marketing
    );
    h.app.actions.push(Action::Go(Location::List(marketing)));
    h.settle();
    h.click("Create in Team Space");
    h.click("Form");
    let fid = h.app.form.open.unwrap();
    assert_eq!(form(&h, fid).list_id, marketing);
    // a space with no List yet: the form asks for one
    h.app.data.spaces.push(Space {
        id: 9100,
        name: "Empty space".into(),
        statuses: default_statuses(),
        ..Default::default()
    });
    h.click("Rail Home");
    h.click("Create in Empty space");
    h.click("Form");
    let fid = h.app.form.open.unwrap();
    assert_eq!(form(&h, fid).list_id, 0);
}

/// Every kind of question filled out on screen makes a task with each
/// answer in its place: name, description, priority, due date and assignee
/// on the task, the others as "question: answer" lines. A problem shows
/// right under its question and goes once it is put right; Submit empties
/// the form again.
#[test]
fn every_kind_of_answer_lands_on_the_task() {
    let mut h = Ui1::new();
    let fid = blank_form(&mut h);
    // ("Made the form" would cover Add question once it is low on the page)
    h.app.toast = None;
    for k in [
        "Priority",
        "Due date",
        "Assignee",
        "Short text",
        "Dropdown",
        "Number",
        "Email",
        "Checkbox",
    ] {
        h.click("Add question");
        h.click(&format!("Kind {}", k));
    }
    assert_eq!(form(&h, fid).fields.len(), 10);
    h.click("Add choice 7");
    h.type_text("Small, Large");
    h.key(egui::Key::Enter);
    h.key(egui::Key::Escape);
    h.click("Fill out");
    h.click("Answer 1");
    h.type_text("New monitor");
    h.click("Answer 2");
    h.type_text("For the design desk");
    h.click("Answer 3 Urgent");
    h.click("Answer 4");
    let day = chrono::Local::now().date_naive() + chrono::Duration::days(3);
    h.click(&format!("Day {}", day));
    h.click("Answer 5");
    h.click("Pick Alex Kim");
    h.click("Answer 6");
    h.type_text("27 inch");
    h.click("Answer 7");
    h.click("Choice Large");
    h.click("Answer 8");
    h.type_text("two");
    h.click("Answer 9");
    h.type_text("desk@team.io");
    h.click("Answer 10");
    let list = form(&h, fid).list_id;
    let n = h.app.data.tasks.len();
    h.click("Submit");
    // the Number answer is refused, under its question
    assert_eq!(h.app.data.tasks.len(), n);
    assert_eq!(h.app.sweep.forms.error_at, Some(7));
    let problem = h.painted_text("\"Number\" needs a number.");
    assert_eq!(problem.len(), 1);
    let (number, email) = (h.rect("Answer 8"), h.rect("Answer 9"));
    assert!(problem[0].0.top() >= number.bottom() && problem[0].0.bottom() <= email.top());
    h.click("Answer 8");
    h.key_with(egui::Key::A, egui::Modifiers::COMMAND);
    h.type_text("2");
    h.click("Submit");
    assert!(h.painted_text("\"Number\" needs a number.").is_empty());
    let t = task_named(&h, "New monitor").clone();
    assert_eq!(t.list_id, list);
    assert_eq!(t.priority, 1);
    assert_eq!(t.due, Some(day));
    assert_eq!(t.assignees, vec![2]);
    assert_eq!(t.form, Some(fid));
    assert_eq!(
        t.description,
        "For the design desk\nShort text: 27 inch\nDropdown: Large\nNumber: 2\nEmail: desk@team.io\nCheckbox: Yes"
    );
    assert!(h.app.form.fill.values().all(|v| v.is_empty()), "emptied");
    assert!(h
        .app
        .toast
        .as_ref()
        .is_some_and(|(m, _)| m.starts_with("Submitted. A task was created in")));
}

/// The table sorts by last edited (newest first) or by name.
#[test]
fn the_forms_table_sorts_by_last_edited_or_name() {
    let mut h = Ui1::new();
    open_forms(&mut h);
    for (tpl, edited) in [
        ("Order Form", 300),
        ("Feedback Form", 100),
        ("Job Application", 200),
    ] {
        h.click(tpl);
        let id = h.app.form.open.unwrap();
        h.app
            .data
            .extra
            .forms
            .iter_mut()
            .find(|f| f.id == id)
            .unwrap()
            .updated = edited;
        h.click("Back to all forms");
    }
    let order = |h: &Ui1| {
        let mut rows: Vec<(f32, String)> = h
            .tree
            .iter()
            .filter_map(|(n, r)| Some((r.top(), n.strip_prefix("Form ")?.to_string())))
            .filter(|(_, n)| !n.starts_with("menu "))
            .collect();
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        rows.into_iter().map(|x| x.1).collect::<Vec<_>>()
    };
    assert_eq!(
        order(&h),
        ["Order Form", "Job Application", "Feedback Form"]
    );
    h.click("Sort forms");
    assert_eq!(
        order(&h),
        ["Feedback Form", "Job Application", "Order Form"]
    );
    h.click("Sort forms");
    assert_eq!(
        order(&h),
        ["Order Form", "Job Application", "Feedback Form"]
    );
}

/// Delete form in the editor asks first, takes the form to Trash and back
/// to the list (its answers' tasks stay); Restore brings it back as it was:
/// questions, tile, maker and List.
#[test]
fn a_deleted_form_comes_back_from_trash_as_it_was() {
    let mut h = Ui1::new();
    open_forms(&mut h);
    h.click("Job Application");
    let fid = h.app.form.open.unwrap();
    h.click("Change icon");
    h.click("Color green");
    h.key(egui::Key::Escape);
    h.click("Fill out");
    h.click("Answer 1");
    h.type_text("Kim Bora");
    h.click("Submit");
    h.click("Edit");
    let before = serde_json::to_string(&form(&h, fid)).unwrap();
    h.click("Delete form");
    assert!(!h
        .painted_text("Delete the form \"Job Application\"? It goes to Trash.")
        .is_empty());
    confirm_delete(&mut h);
    assert!(h.app.data.extra.forms.iter().all(|f| f.id != fid));
    assert_eq!(h.app.form.open, None);
    assert!(!h.has("Open form Job Application"));
    task_named(&h, "Kim Bora");
    h.app.modal = Some(Modal::Trash);
    h.settle();
    h.click("Restore");
    h.key(egui::Key::Escape);
    assert_eq!(serde_json::to_string(&form(&h, fid)).unwrap(), before);
    assert!(h.has("Open form Job Application"));
    h.click("Open form Job Application");
    h.click("Answers");
    assert!(h.has("Answer task Kim Bora"), "its answers are its again");
}

/// The Answers tab and the header's count follow the tasks: one closed
/// moves from Not done to Done, one archived or deleted leaves.
#[test]
fn answers_follow_their_tasks() {
    let mut h = Ui1::new();
    open_forms(&mut h);
    h.click("IT Requests");
    h.click("Fill out");
    for n in ["Mouse", "Keyboard", "Webcam"] {
        h.click("Answer 1");
        h.type_text(n);
        h.click("Submit");
    }
    h.click("Answers");
    let rows = |h: &Ui1| {
        let mut v: Vec<String> = h
            .tree
            .iter()
            .filter_map(|(n, _)| n.strip_prefix("Answer task ").map(String::from))
            .collect();
        v.sort();
        v
    };
    assert_eq!(rows(&h), ["Keyboard", "Mouse", "Webcam"]);
    let mut t = task_named(&h, "Mouse").clone();
    t.status = h
        .app
        .data
        .statuses_for_list(t.list_id)
        .last()
        .unwrap()
        .name
        .clone();
    h.app.apply(Action::Replace(t));
    h.settle();
    h.click("Done answers");
    assert_eq!(rows(&h), ["Mouse"]);
    h.click("Not done answers");
    assert_eq!(rows(&h), ["Keyboard", "Webcam"]);
    h.click("All answers");
    let kb = task_named(&h, "Keyboard").id;
    h.app.apply(Action::DeleteTask(kb));
    let wc = task_named(&h, "Webcam").id;
    h.app
        .data
        .tasks
        .iter_mut()
        .find(|t| t.id == wc)
        .unwrap()
        .archived = true;
    h.app.dirty = true;
    h.settle();
    assert_eq!(rows(&h), ["Mouse"]);
    assert!(!h.painted_text("1 answer").is_empty());
    h.click("Back to all forms");
    h.click("Form IT Requests");
    h.click("Answers");
    h.click("Open the form's List");
    assert_eq!(h.app.section, Section::Home);
    assert_eq!(h.app.loc, Location::List(task_named(&h, "Mouse").list_id));
}

/// Searching forms takes a Korean syllable while it is still being put
/// together, ignores case and spaces around, and says when nothing matches.
#[test]
fn the_forms_search_takes_korean_case_and_spaces() {
    let mut h = Ui1::new();
    crate::i18n::set_lang(crate::i18n::Lang::Ko);
    open_forms(&mut h);
    h.app.new_form_from(Some(0));
    h.app.new_form_from(Some(4));
    h.app.form.open = None;
    h.settle();
    h.click("Find a form");
    h.frame(vec![
        egui::Event::Ime(egui::ImeEvent::Enabled),
        egui::Event::Ime(egui::ImeEvent::Preedit("피".into())),
    ]);
    h.settle();
    let korean = (h.has("Form 피드백 양식"), h.has("Form IT 요청"));
    crate::i18n::set_lang(crate::i18n::Lang::En);
    assert_eq!(
        korean,
        (true, false),
        "narrowed while the syllable is unfinished"
    );
    h.app.sweep.forms.search = "  it  ".into();
    h.settle();
    assert!(h.has("Form IT 요청") && !h.has("Form 피드백 양식"));
    h.app.sweep.forms.search = "zzz".into();
    h.settle();
    assert_eq!(
        h.painted_text("No form has that name").len(),
        2,
        "sidebar and table"
    );
}

/// An answer from an app that doesn't record its form (0.1.21 and older):
/// the history line "submitted the form <name>" on a task in `list`.
fn old_app_answer(h: &mut Ui1, list: u64, form_name: &str, task: &str) {
    h.app.pending.log = Some(format!("submitted the form {}", form_name));
    h.app.apply(Action::Add {
        list,
        name: task.into(),
        status: None,
        priority: 0,
        assignees: vec![],
        due: None,
        parent: None,
        open: false,
    });
    assert_eq!(task_named(h, task).form, None);
    h.settle();
}

/// Renaming a form keeps the answers older apps sent it, which are found
/// by the form's name: they are tied to the form before the name changes.
/// So does making a second form of the same name from the template.
#[test]
fn older_answers_stay_with_a_renamed_form() {
    let mut h = Ui1::new();
    open_forms(&mut h);
    h.click("IT Requests");
    let fid = h.app.form.open.unwrap();
    let list = form(&h, fid).list_id;
    old_app_answer(&mut h, list, "IT Requests", "Printer offline");
    h.click("Answers");
    assert!(h.has("Answer task Printer offline"));
    h.click("Edit");
    h.click("Form name");
    h.key_with(egui::Key::A, egui::Modifiers::COMMAND);
    h.type_text("Help desk");
    assert_eq!(form(&h, fid).name, "Help desk");
    h.click("Answers");
    assert!(h.has("Answer task Printer offline"), "still its answer");
    assert_eq!(task_named(&h, "Printer offline").form, Some(fid));
    // a second "Help desk"... from the IT Requests template, renamed alike
    old_app_answer(&mut h, list, "Help desk", "Scanner jam");
    h.click("Back to all forms");
    h.click("IT Requests");
    let twin = h.app.form.open.unwrap();
    assert_ne!(twin, fid);
    h.click("Form name");
    h.key_with(egui::Key::A, egui::Modifiers::COMMAND);
    h.type_text("Help desk");
    h.click("Answers");
    assert!(!h.has("Answer task Scanner jam"), "the twin didn't take it");
    h.app.form.open = Some(fid);
    h.settle();
    assert!(h.has("Answer task Scanner jam"));
    assert!(h.has("Answer task Printer offline"));
}

/// Two forms already sharing a name (two made from one template) each get
/// the older answers that went to their own List.
#[test]
fn older_answers_to_same_named_forms_are_told_apart_by_list() {
    let mut h = Ui1::new();
    h.hover(pos2(700.0, 450.0));
    let ideas = list_id(&h, "Ideas");
    let main = h.app.data.first_list().unwrap();
    assert_ne!(ideas, main);
    let mut ids = vec![];
    for list in [main, ideas] {
        let id = h.app.data.new_id();
        h.app.data.extra.forms.push(Form {
            id,
            name: "Feedback Form".into(),
            list_id: list,
            owner: h.app.data.me,
            ..Default::default()
        });
        ids.push(id);
    }
    old_app_answer(&mut h, main, "Feedback Form", "Loved the demo");
    old_app_answer(&mut h, ideas, "Feedback Form", "More dark mode");
    h.app.section = Section::Forms;
    for (id, mine, other) in [
        (ids[0], "Loved the demo", "More dark mode"),
        (ids[1], "More dark mode", "Loved the demo"),
    ] {
        h.app.form.open = Some(id);
        h.app.form.tab = FormTab::Answers;
        h.settle();
        assert!(h.has(&format!("Answer task {}", mine)));
        assert!(!h.has(&format!("Answer task {}", other)));
    }
}

/// A form from an older app (no maker, tile or edit time saved) is listed,
/// opens on each tab and takes answers.
#[test]
fn an_older_form_opens_and_takes_answers() {
    let mut h = Ui1::new();
    let list = h.app.data.first_list().unwrap();
    let old = format!(
        r#"{{"id":4242,"name":"Old one","list_id":{},"description":"d","fields":[{{"label":"T","map":"name"}}]}}"#,
        list
    );
    h.app
        .data
        .extra
        .forms
        .push(serde_json::from_str(&old).unwrap());
    open_forms(&mut h);
    assert!(h.has("Form Old one") && h.has("Open form Old one"));
    h.click("My forms");
    assert!(h.has("Form Old one"), "in My forms too (no maker saved)");
    h.click("Form Old one");
    h.click("Answers");
    assert!(!h.painted_text("No answers yet").is_empty());
    h.click("Fill out");
    h.click("Answer 1");
    h.type_text("Still works");
    h.click("Submit");
    assert_eq!(task_named(&h, "Still works").form, Some(4242));
}

/// A form restored from Trash while another form of its name is in another
/// List gets back the older answers that went to its own List; the other
/// form keeps its own.
#[test]
fn a_restored_form_gets_back_its_older_answers_beside_a_namesake() {
    let mut h = Ui1::new();
    h.hover(pos2(700.0, 450.0));
    let main = h.app.data.first_list().unwrap();
    let ideas = list_id(&h, "Ideas");
    let mut ids = vec![];
    for list in [main, ideas] {
        let id = h.app.data.new_id();
        h.app.data.extra.forms.push(Form {
            id,
            name: "IT Requests".into(),
            list_id: list,
            owner: h.app.data.me,
            ..Default::default()
        });
        ids.push(id);
    }
    old_app_answer(&mut h, main, "IT Requests", "Printer offline");
    old_app_answer(&mut h, ideas, "IT Requests", "Idea box broken");
    h.app.remove_item("form", ids[0]);
    h.app.modal = Some(Modal::Trash);
    h.settle();
    h.click("Restore");
    h.key(egui::Key::Escape);
    assert_ne!(task_named(&h, "Printer offline").form, Some(ids[1]));
    h.app.section = Section::Forms;
    for (id, mine, other) in [
        (ids[0], "Printer offline", "Idea box broken"),
        (ids[1], "Idea box broken", "Printer offline"),
    ] {
        h.app.form.open = Some(id);
        h.app.form.tab = FormTab::Answers;
        h.settle();
        assert!(h.has(&format!("Answer task {}", mine)));
        assert!(!h.has(&format!("Answer task {}", other)));
    }
}

/// With the sidebar dragged as wide as it goes in the smallest window, the
/// header's tabs still stop before the star (they drop their icons, and
/// the name if need be), and the star still works.
#[test]
fn the_header_fits_beside_the_widest_sidebar() {
    let mut h = Ui1::sized(960.0, 560.0);
    h.app.new_form_from(Some(4));
    let fid = h.app.form.open.unwrap();
    h.app.data.extra.forms[0].name = "A long form name that goes on".into();
    h.settle();
    let edge = h.rect("Close sidebar").right() + 9.0;
    h.drag_by(pos2(edge, 300.0), pos2(edge + 300.0, 300.0));
    let star = h.rect(&format!("Star form:{}", fid));
    let answers = h.rect("Answers");
    assert!(
        answers.right() + 4.0 <= star.left(),
        "the tabs end at {}, the star starts at {}",
        answers.right(),
        star.left()
    );
    h.click(&format!("Star form:{}", fid));
    assert!(h.app.data.extra.starred.contains(&format!("form:{}", fid)));
    h.click("Fill out");
    assert_eq!(h.app.form.tab, FormTab::Fill);
}

/// An Assignee question offers the people on the team, not someone only
/// invited who hasn't joined yet (as watchers and checklist items don't).
#[test]
fn an_assignee_question_leaves_out_people_not_joined_yet() {
    let mut h = Ui1::new();
    h.app.data.members.push(Member {
        id: 77,
        name: "Invited Ivy".into(),
        invited: true,
        ..Default::default()
    });
    blank_form(&mut h);
    h.click("Add question");
    h.click("Kind Assignee");
    h.click("Fill out");
    h.click("Answer 3");
    assert!(h.has("Pick Alex Kim"));
    assert!(!h.has("Pick Invited Ivy"));
}

/// A question whose text was cleared reads "Untitled question" on Fill
/// out, in the problem Submit finds and in the task it makes, not "".
#[test]
fn a_question_without_text_shows_as_untitled() {
    let mut h = Ui1::new();
    blank_form(&mut h);
    h.click("Question 2 kind");
    h.click("Kind Short text");
    h.click("Question 2");
    h.key_with(egui::Key::A, egui::Modifiers::COMMAND);
    h.key(egui::Key::Backspace);
    h.click("Required 2");
    assert!(!h
        .painted_text("Added to the task description as \"Untitled question: answer\"")
        .is_empty());
    assert!(h.has("2 · Untitled question"), "the panel's list");
    h.click("Fill out");
    assert!(!h.painted_text("Untitled question").is_empty());
    h.click("Answer 1");
    h.type_text("Untitled test");
    h.click("Submit");
    assert!(!h
        .painted_text("Please answer \"Untitled question\".")
        .is_empty());
    h.click("Answer 2");
    h.type_text("an answer");
    h.click("Submit");
    assert_eq!(
        task_named(&h, "Untitled test").description,
        "Untitled question: an answer"
    );
}

/// In "Will be created", two questions that both go to the description sit
/// as whole chips, the second on its own row when it doesn't fit beside the
/// first: it used to wrap a letter per line in the space left.
#[test]
fn will_be_created_chips_wrap_whole() {
    let mut h = Ui1::new();
    open_forms(&mut h);
    h.click("Feedback Form");
    let fid = h.app.form.open.unwrap();
    let qs: Vec<String> = form(&h, fid)
        .fields
        .iter()
        .enumerate()
        .map(|(i, q)| format!("{} \u{00B7} {}", i + 1, q.label))
        .collect();
    for q in &qs {
        let shown = h.painted_text(q);
        assert_eq!(shown.len(), 1, "{:?} is drawn whole once", q);
        assert!(
            shown[0].0.height() < 20.0,
            "{:?} is one line, not {:?}",
            q,
            shown[0].0
        );
    }
}

/// Long dropdown choices in the smallest window start new rows instead of
/// running past the window, so every choice's × can be pressed.
#[test]
fn long_choices_wrap_inside_the_window() {
    let mut h = Ui1::sized(960.0, 560.0);
    h.app.new_form();
    h.settle();
    let fid = h.app.form.open.unwrap();
    h.click("Question 2 kind");
    h.click("Kind Dropdown");
    h.click("Add choice 2");
    h.type_text(
        "A rather long choice that has many words in it, Short, \
         Another quite long choice text here for wrapping, \
         아주 긴 한국어 선택지 이름이 여기 들어갑니다 정말 길게",
    );
    h.key(egui::Key::Enter);
    h.settle();
    let opts = form(&h, fid).fields[1].options.clone();
    assert_eq!(opts.len(), 4);
    for o in &opts {
        let x = h.rect(&format!("Remove choice {}", o));
        assert!(x.right() <= h.size.x, "{:?}'s × is at {:?}", o, x);
    }
    let last = opts[3].clone();
    h.click(&format!("Remove choice {}", last));
    assert!(!form(&h, fid).fields[1].options.contains(&last));
}

/// A blank form with two dropdown questions after Title and Details,
/// "Colour" (3) and "Size" (4), open on Edit.
fn form_with_two_dropdowns(h: &mut Ui1) -> u64 {
    let fid = blank_form(h);
    let f = h
        .app
        .data
        .extra
        .forms
        .iter_mut()
        .find(|f| f.id == fid)
        .unwrap();
    for name in ["Colour", "Size"] {
        f.fields.push(FormField {
            label: name.into(),
            map: "dropdown".into(),
            ..Default::default()
        });
    }
    h.settle();
    fid
}

/// A teammate's change takes the form's first question away.
fn teammate_removes_first_question(h: &mut Ui1, fid: u64) {
    let f = h
        .app
        .data
        .extra
        .forms
        .iter_mut()
        .find(|f| f.id == fid)
        .unwrap();
    f.fields.remove(0);
    h.app.dirty = true;
    h.settle();
}

/// (text, choices) of each question.
fn questions_now(h: &Ui1, fid: u64) -> Vec<(String, Vec<String>)> {
    form(h, fid)
        .fields
        .iter()
        .map(|q| (q.label.clone(), q.options.clone()))
        .collect()
}

#[test]
fn a_choice_being_typed_stays_on_its_question_when_a_teammate_removes_an_earlier_one() {
    let mut h = Ui1::new();
    let fid = form_with_two_dropdowns(&mut h);
    h.click("Add choice 3");
    h.type_text("Re");
    teammate_removes_first_question(&mut h, fid);
    h.type_text("d");
    h.key(egui::Key::Enter);
    h.settle();
    assert_eq!(
        questions_now(&h, fid),
        [
            ("Details".to_string(), vec![]),
            ("Colour".to_string(), vec!["Red".to_string()]),
            ("Size".to_string(), vec![]),
        ]
    );
}

#[test]
fn a_question_being_renamed_stays_itself_when_a_teammate_removes_an_earlier_one() {
    let mut h = Ui1::new();
    let fid = form_with_two_dropdowns(&mut h);
    h.click("Question 3");
    h.key(egui::Key::End);
    h.type_text(" one");
    teammate_removes_first_question(&mut h, fid);
    h.type_text(" two");
    h.settle();
    let names: Vec<String> = questions_now(&h, fid).into_iter().map(|q| q.0).collect();
    assert_eq!(names, ["Details", "Colour one two", "Size"]);
}

#[test]
fn a_dragged_question_stays_itself_when_a_teammate_removes_an_earlier_one() {
    let mut h = Ui1::new();
    let fid = form_with_two_dropdowns(&mut h);
    let from = h.find("Drag question 3").expect("the handle");
    let press = |pressed| egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    h.frame(vec![egui::Event::PointerMoved(from)]);
    h.frame(vec![press(true)]);
    for i in 1..=4 {
        h.frame(vec![egui::Event::PointerMoved(
            from - vec2(0.0, 5.0 * i as f32),
        )]);
    }
    teammate_removes_first_question(&mut h, fid);
    // dropped above what is now the first question
    let to = h.find("Drag question 1").expect("the first handle");
    for i in 1..=8 {
        h.frame(vec![egui::Event::PointerMoved(
            from + (to - from) * (i as f32 / 8.0),
        )]);
    }
    h.frame(vec![egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Default::default(),
    }]);
    h.settle();
    let names: Vec<String> = questions_now(&h, fid).into_iter().map(|q| q.0).collect();
    assert_eq!(names, ["Colour", "Details", "Size"]);
}

#[test]
fn an_answer_being_typed_stays_on_its_question_when_a_teammate_removes_an_earlier_one() {
    let mut h = Ui1::new();
    let fid = blank_form(&mut h);
    let f = h
        .app
        .data
        .extra
        .forms
        .iter_mut()
        .find(|f| f.id == fid)
        .unwrap();
    for name in ["Where", "When"] {
        f.fields.push(FormField {
            label: name.into(),
            map: "text".into(),
            ..Default::default()
        });
    }
    h.settle();
    h.click("Fill out");
    h.click("Answer 3");
    h.type_text("Kit");
    teammate_removes_first_question(&mut h, fid);
    h.type_text("chen");
    h.settle();
    // Details, Where, When now
    let fill = &h.app.form.fill;
    assert_eq!(
        fill.get(&1).map(|s| s.as_str()),
        Some("Kitchen"),
        "{fill:?}"
    );
    assert_eq!(fill.get(&2).map_or("", |s| s.as_str()), "", "{fill:?}");
}
