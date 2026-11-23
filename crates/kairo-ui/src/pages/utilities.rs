//! Utilities: every utility (and planned ones), filtered by the category
//! chips above the list or the sidebar search.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;
use kairo_core::UtilityId;

use crate::catalog::{self, Category};
use crate::shell::Shell;
use crate::widgets;

pub struct UtilitiesPage {
    pub root: gtk::Box,
    pub filter: Rc<Filter>,
}

/// Shows rows matching the selected category and the sidebar search text.
pub struct Filter {
    rows: Vec<(adw::ActionRow, Category, String)>,
    category: Cell<Category>,
    query: RefCell<String>,
    chips: Vec<(Category, gtk::ToggleButton)>,
    empty: gtk::Label,
}

impl Filter {
    pub fn set_query(&self, query: &str) {
        *self.query.borrow_mut() = query.to_lowercase();
        if !query.is_empty() && self.category.get() != Category::All {
            // Search always spans every category.
            if let Some((_, all)) = self.chips.first() {
                all.set_active(true);
            }
        }
        self.apply();
    }

    fn set_category(&self, category: Category) {
        self.category.set(category);
        self.apply();
    }

    fn apply(&self) {
        let query = self.query.borrow();
        let mut shown = 0;
        for (row, category, haystack) in &self.rows {
            let visible =
                self.category.get().contains(*category) && haystack.contains(query.as_str());
            row.set_visible(visible);
            shown += usize::from(visible);
        }
        self.empty.set_visible(shown == 0);
    }
}

pub fn page(shell: &Rc<Shell>) -> UtilitiesPage {
    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list"])
        .build();

    let mut rows = Vec::new();
    for id in UtilityId::ALL {
        let row = utility_row(shell, id);
        list.append(&row);
        rows.push((
            row,
            catalog::category(id),
            format!("{} {}", id.display_name(), id.description()).to_lowercase(),
        ));
    }
    for planned in &catalog::PLANNED {
        let row = adw::ActionRow::builder()
            .title(planned.name)
            .subtitle(planned.description)
            // Plain text: "&" in a name would otherwise be invalid markup.
            .use_markup(false)
            .css_classes(["planned"])
            .build();
        row.add_prefix(&widgets::icon_tile(planned.icon, false));
        row.add_suffix(
            &gtk::Label::builder()
                .label("Planned")
                .valign(gtk::Align::Center)
                .css_classes(["planned-pill"])
                .build(),
        );
        list.append(&row);
        rows.push((
            row,
            planned.category,
            format!("{} {}", planned.name, planned.description).to_lowercase(),
        ));
    }

    // Category chips, "All" first, in one row; it scrolls sideways only if
    // the window is too narrow for all of them.
    let chip_box = gtk::Box::builder()
        .spacing(6)
        .css_classes(["filter-chips"])
        .build();
    let chip_scroller = gtk::ScrolledWindow::builder()
        .child(&chip_box)
        .vscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .build();
    let mut chips: Vec<(Category, gtk::ToggleButton)> = Vec::new();
    for category in Category::ALL {
        let chip = gtk::ToggleButton::builder()
            .label(category.chip_label())
            .css_classes(["filter-chip"])
            .build();
        if let Some((_, first)) = chips.first() {
            chip.set_group(Some(first));
        }
        chip_box.append(&chip);
        chips.push((category, chip));
    }

    let empty = widgets::label("No utilities match.", &["page-subtitle"]);
    empty.set_visible(false);
    let filter = Rc::new(Filter {
        rows,
        category: Cell::new(Category::All),
        query: RefCell::new(String::new()),
        chips: chips.clone(),
        empty: empty.clone(),
    });
    for (category, chip) in &chips {
        let category = *category;
        chip.connect_toggled(glib::clone!(
            #[weak]
            filter,
            move |chip| {
                if chip.is_active() {
                    filter.set_category(category);
                }
            }
        ));
    }
    if let Some((_, all)) = chips.first() {
        all.set_active(true);
    }

    let (scroller, body) = widgets::page_body(900);
    let header = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(4)
        .build();
    header.append(&widgets::label("Utilities", &["page-heading"]));
    header.append(&widgets::label(
        "Browse, enable and configure Kairo's utilities. Click a shortcut to change it.",
        &["page-subtitle"],
    ));
    body.append(&header);
    body.append(&chip_scroller);
    body.append(&list);
    body.append(&empty);

    let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    root.append(&scroller);
    UtilitiesPage { root, filter }
}

fn utility_row(shell: &Rc<Shell>, id: UtilityId) -> adw::ActionRow {
    let row = adw::ActionRow::builder()
        .title(id.display_name())
        .subtitle(id.description())
        .use_markup(false)
        .activatable(true)
        .build();
    row.add_prefix(&widgets::icon_tile(catalog::icon(id), false));

    // The shortcut, as a button that opens the editor.
    if id.is_launchable() {
        let shortcut = gtk::Button::builder()
            .child(&shell.shortcut_label(id))
            .tooltip_text("Change shortcut")
            .valign(gtk::Align::Center)
            .css_classes(["flat", "shortcut-button"])
            .build();
        let weak = shell.weak();
        shortcut.connect_clicked(move |_| {
            if let Some(shell) = weak.upgrade() {
                shell.edit_shortcut(id);
            }
        });
        row.add_suffix(&shortcut);
    }

    let switch = gtk::Switch::builder()
        .action_name(format!("win.enable-{id}"))
        .valign(gtk::Align::Center)
        .build();
    switch.update_property(&[gtk::accessible::Property::Label(&format!(
        "Enable {}",
        id.display_name()
    ))]);
    row.add_suffix(&switch);
    row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));

    let weak = shell.weak();
    row.connect_activated(move |_| {
        if let Some(shell) = weak.upgrade() {
            shell.open_detail(id);
        }
    });
    row
}
