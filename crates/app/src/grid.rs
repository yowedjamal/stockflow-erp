//! JSON data grid — TableDelegate bridging our `Vec<Map<String, Value>>`
//! rows to gpui-component's Table: sortable columns, resizable, striped,
//! right-aligned money, French labels, friendly empty state.

use gpui::{div, px, rgb, App, Context, IntoElement, ParentElement, Styled, Window};
use gpui_component::table::{Column, ColumnSort, TableDelegate, TableState};
use rust_decimal::Decimal;
use serde_json::{Map, Value};

use crate::ui::{c, cell_text, column_label, column_width, is_money};

pub struct JsonTable {
    pub cols: Vec<String>,
    columns: Vec<Column>,
    pub rows: Vec<Map<String, Value>>,
    pub empty_msg: String,
    /// When true, a `due_date` in the past renders red.
    pub highlight_overdue: bool,
}

fn build_columns(cols: &[String]) -> Vec<Column> {
    cols.iter()
        .map(|k| {
            let mut col = Column::new(k.clone(), column_label(k))
                .width(px(column_width(k)))
                .sortable()
                .resizable(true);
            if is_money(k) {
                col = col.text_right();
            }
            col
        })
        .collect()
}

impl JsonTable {
    pub fn new(cols: Vec<String>, empty_msg: String) -> Self {
        JsonTable {
            columns: build_columns(&cols),
            cols,
            rows: Vec::new(),
            empty_msg,
            highlight_overdue: false,
        }
    }

    /// Column keys changed (other tab/endpoint) — rebuild column defs.
    pub fn set_cols(&mut self, cols: Vec<String>) {
        if self.cols != cols {
            self.columns = build_columns(&cols);
            self.cols = cols;
        }
    }

    fn sort_rows(&mut self, key: &str, desc: bool) {
        fn num(v: &Value) -> Option<Decimal> {
            match v {
                Value::Number(n) => n.to_string().parse().ok(),
                Value::String(s) => s.parse().ok(),
                _ => None,
            }
        }
        self.rows.sort_by(|a, b| {
            let av = a.get(key).unwrap_or(&Value::Null);
            let bv = b.get(key).unwrap_or(&Value::Null);
            match (num(av), num(bv)) {
                (Some(x), Some(y)) => x.cmp(&y),
                _ => cell_text(key, av).cmp(&cell_text(key, bv)),
            }
        });
        if desc {
            self.rows.reverse();
        }
    }
}

impl TableDelegate for JsonTable {
    fn columns_count(&self, _cx: &App) -> usize {
        self.columns.len()
    }

    fn rows_count(&self, _cx: &App) -> usize {
        self.rows.len()
    }

    fn column(&self, col_ix: usize, _cx: &App) -> &Column {
        &self.columns[col_ix]
    }

    fn perform_sort(
        &mut self,
        col_ix: usize,
        sort: ColumnSort,
        _window: &mut Window,
        _cx: &mut Context<TableState<Self>>,
    ) {
        match sort {
            ColumnSort::Ascending => self.sort_rows(&self.cols[col_ix].clone(), false),
            ColumnSort::Descending => self.sort_rows(&self.cols[col_ix].clone(), true),
            _ => {}
        }
    }

    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _window: &mut Window,
        _cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let key = &self.cols[col_ix];
        let v = self
            .rows
            .get(row_ix)
            .and_then(|r| r.get(key))
            .cloned()
            .unwrap_or(Value::Null);
        let overdue = self.highlight_overdue
            && key == "due_date"
            && v.as_str()
                .is_some_and(|d| d < chrono::Utc::now().format("%Y-%m-%d").to_string().as_str());
        let d = div().child(cell_text(key, &v));
        if overdue {
            d.text_color(rgb(c::danger()))
        } else {
            d
        }
    }

    fn render_empty(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_color(rgb(c::muted()))
            .child(self.empty_msg.clone())
    }
}
