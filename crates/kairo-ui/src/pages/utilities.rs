//! Utilities: every utility (and planned ones) filtered by category or search.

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
    heading: gtk::Label,
    categories: gtk::ListBox,
}

impl Filter {
    pub fn set_query(&self, query: &str) {
        *self.query.borrow_mut() = query.to_lowercase();
        if !query.is_empty() && self.category.get() != Category::All {
            // Search always spans every category.
            self.categories
                .select_row(self.categories.row_at_index(0).as_ref());
        }
        self.apply();
    }

    fn set_category(&self, category: Category) {
        self.category.set(category);
        self.heading.set_label(category.title());
        self.apply();
    }

    fn apply(&self) {
        let query = self.query.borrow();
        for (row, category, haystack) in &self.rows {
            row.set_visible(
                self.category.get().contains(*category) && haystack.contains(query.as_str()),
            );
        }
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

    let categories = widgets::nav_list();
    for category in Category::ALL {
        categories.append(&widgets::nav_row(category.icon(), category.title()));
    }

    let heading = widgets::label(Category::All.title(), &["page-heading"]);
    let filter = Rc::new(Filter {
        rows,
        category: Cell::new(Category::All),
        query: RefCell::new(String::new()),
        heading: heading.clone(),
        categories: categories.clone(),
    });

    categories.connect_row_selected(glib::clone!(
        #[weak(rename_to = filter)]
        filter,
        move |_, row| {
            if let Some(row) = row {
                filter.set_category(Category::ALL[row.index() as usize]);
            }
        }
    ));
    categories.select_row(categories.row_at_index(0).as_ref());

    let (scroller, body) = widgets::page_body(900);
    let header = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(4)
        .build();
    header.append(&heading);
    header.append(&widgets::label(
        "Browse, enable and configure Kairo's utilities.",
        &["page-subtitle"],
    ));
    body.append(&header);
    body.append(&list);

    let categories_pane = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .width_request(220)
        .margin_top(12)
        .css_classes(["subnav-pane"])
        .build();
    categories_pane.append(&categories);

    let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    root.append(&categories_pane);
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
