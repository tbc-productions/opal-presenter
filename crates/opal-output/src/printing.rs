//! The core's print port: running orders as PDF files, drawn by
//! `opal_render::print`.

use opal_core::ports::{OrderSheet, PrintPort};
use opal_render::print::{Choices, Order, Row, Section, Words, order_pdf};

/// Makes printable running orders for the core (`service.export_order`
/// and `service.print_order`).
#[derive(Debug, Default, Clone, Copy)]
pub struct OrderPrinter;

impl PrintPort for OrderPrinter {
    fn order_pdf(&self, sheet: &OrderSheet) -> Result<Vec<u8>, String> {
        let options = sheet.options;
        let order = Order {
            title: sheet.title.clone(),
            date: sheet.date.clone(),
            time: sheet.time.clone(),
            planned_length: sheet.planned_length,
            rows: sheet
                .rows
                .iter()
                .map(|row| Row {
                    heading: row.heading,
                    kind: row.kind.clone(),
                    title: row.title.clone(),
                    variation: row.variation.clone(),
                    start: row.start,
                    length: row.length,
                    notes: row.notes.clone(),
                    words: row.words.clone(),
                    sections: row
                        .sections
                        .iter()
                        .map(|section| Section {
                            start: section.start,
                            kind: section.kind.clone(),
                            number: section.number.clone(),
                            label: section.label.clone(),
                        })
                        .collect(),
                    picture: row.picture.clone(),
                    slides: row.slides.clone(),
                })
                .collect(),
            choices: Choices {
                header: options.header,
                page_numbers: options.page_numbers,
                start_times: options.start_times,
                lengths: options.lengths,
                notes: options.notes,
                sections: options.sections,
                icons: options.icons,
                thumbnails: options.thumbnails,
                dividers: options.dividers,
                colour: options.colour,
                letter: options.paper == opal_api::PaperSize::Letter,
            },
            section_colours: sheet.section_colours.clone(),
        };
        Ok(order_pdf(&order, &Words::en_au()))
    }
}
