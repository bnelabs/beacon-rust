#[cfg(not(target_arch = "wasm32"))]
use std::{
    fs::File,
    io::{BufWriter, Write},
    path::Path,
};

use anyhow::{Context, Result};
use beacon_core::Run;
use pdf_writer::{Content, Name, Pdf, Rect, Ref, Str};
use rust_xlsxwriter::{Color, Format, Workbook, Worksheet};

const NAVY: (f32, f32, f32) = (0.094, 0.153, 0.2);
const TEAL: (f32, f32, f32) = (0.114, 0.376, 0.349);
const SLATE: (f32, f32, f32) = (0.306, 0.376, 0.424);
const WHITE: (f32, f32, f32) = (1.0, 1.0, 1.0);
const BODY: Name<'_> = Name(b"Body");
const STRONG: Name<'_> = Name(b"Strong");

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn write(run: &Run, folder: &Path) -> Result<()> {
    let mut workbook = Workbook::new();
    workbook_sheets(run, &mut workbook)?;
    let workbook_file = File::create(folder.join("clearing.xlsx"))?;
    let mut workbook_output = BufWriter::new(&workbook_file);
    workbook.save_to_writer(&mut workbook_output)?;
    workbook_output.flush()?;
    workbook_file.sync_all()?;

    let mut pdf_file = File::create(folder.join("summary.pdf"))?;
    pdf_file.write_all(&summary_pdf(run))?;
    pdf_file.sync_all()?;
    Ok(())
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn spreadsheet(run: &Run) -> Result<Vec<u8>> {
    let mut workbook = Workbook::new();
    workbook_sheets(run, &mut workbook)?;
    Ok(workbook.save_to_buffer()?)
}

fn workbook_sheets(run: &Run, workbook: &mut Workbook) -> Result<()> {
    let title = Format::new()
        .set_font_size(18)
        .set_bold()
        .set_font_color(Color::RGB(0x182733));
    let header = Format::new()
        .set_bold()
        .set_background_color(Color::RGB(0x182733))
        .set_font_color(Color::White);
    let strong = Format::new()
        .set_bold()
        .set_font_color(Color::RGB(0x1D6059));
    let result = &run.result;
    let dataset = &run.inputs.manifest;
    let unit = dataset.network.unit.as_str();
    let edition = run
        .inputs
        .network
        .as_ref()
        .context("The report needs a certified network.")?;
    let sheet = workbook.add_worksheet();
    sheet.set_name("Overview")?;
    sheet.set_column_width(0, 30)?;
    sheet.set_column_width(1, 72)?;
    sheet.write_string_with_format(0, 0, "BEACON clearing report", &title)?;
    sheet.set_row_height(0, 30)?;
    sheet.write_string_with_format(2, 0, "Unpaid obligations", &strong)?;
    sheet.write_number_with_format(2, 1, result.total_shortfall, &strong)?;
    sheet.write_string(3, 0, "Total amount due")?;
    sheet.write_number(3, 1, result.total_nominal)?;
    sheet.write_string(4, 0, "Total amount paid")?;
    sheet.write_number(4, 1, result.total_paid)?;
    sheet.write_string(5, 0, "Institutions in default")?;
    sheet.write_number(
        5,
        1,
        result
            .institutions
            .iter()
            .filter(|row| row.defaulted)
            .count() as f64,
    )?;
    sheet.write_string(6, 0, "Largest solver error")?;
    sheet.write_number(6, 1, result.residual_max_abs)?;
    let evidence = [
        ("Dataset", dataset.title.clone()),
        ("Dataset ID", dataset.dataset_id.clone()),
        ("Data type", dataset.data_kind.to_string()),
        ("Known by (UTC)", run.inputs.as_of.to_rfc3339()),
        ("Currency", unit.to_owned()),
        ("Network date", edition.data.period.to_string()),
        ("Network revision", edition.data.revision.to_string()),
        (
            "Solver status",
            if result.converged {
                "Settled"
            } else {
                "Did not settle"
            }
            .to_owned(),
        ),
        ("Solver version", run.solver.version.clone()),
        ("Input SHA-256", run.certificate.input_digest.clone()),
        ("Scenario SHA-256", run.scenario_digest.clone()),
    ];
    sheet.write_string_with_format(8, 0, "Inputs and checks", &header)?;
    for (index, (label, value)) in evidence.iter().enumerate() {
        sheet.write_string(index as u32 + 9, 0, *label)?;
        sheet.write_string(index as u32 + 9, 1, value)?;
    }

    let sheet = workbook.add_worksheet();
    sheet.set_name("Institutions")?;
    prepare_sheet(
        sheet,
        &[
            "Institution",
            "Cash",
            "Due",
            "Paid",
            "Received",
            "Unpaid",
            "Creditor loss",
            "Defaulted",
            "Solver error",
        ],
        &header,
    )?;
    for (index, entry) in result.institutions.iter().enumerate() {
        let row = index as u32 + 1;
        sheet.write_string(row, 0, &entry.institution)?;
        for (column, amount) in [
            entry.endowment,
            entry.nominal,
            entry.paid,
            entry.received,
            entry.shortfall,
            entry.creditor_loss,
        ]
        .into_iter()
        .enumerate()
        {
            sheet.write_number(row, (column + 1) as u16, amount)?;
        }
        sheet.write_boolean(row, 7, entry.defaulted)?;
        sheet.write_number(row, 8, entry.residual)?;
    }
    sheet.autofilter(0, 0, result.institutions.len() as u32, 8)?;

    let sheet = workbook.add_worksheet();
    sheet.set_name("Obligations")?;
    prepare_sheet(
        sheet,
        &["Debtor", "Creditor", "Amount due", "Currency"],
        &header,
    )?;
    for (index, edge) in edition.data.liabilities.iter().enumerate() {
        let row = index as u32 + 1;
        sheet.write_string(row, 0, &edge.debtor)?;
        sheet.write_string(row, 1, &edge.creditor)?;
        sheet.write_number(row, 2, edge.amount)?;
        sheet.write_string(row, 3, unit)?;
    }
    sheet.autofilter(0, 0, edition.data.liabilities.len() as u32, 3)?;
    Ok(())
}

fn prepare_sheet(sheet: &mut Worksheet, headings: &[&str], header: &Format) -> Result<()> {
    sheet.set_freeze_panes(1, 0)?;
    for (column, label) in headings.iter().enumerate() {
        sheet.set_column_width(column as u16, if column == 0 { 28 } else { 17 })?;
        sheet.write_string_with_format(0, column as u16, *label, header)?;
    }
    Ok(())
}

pub(crate) fn summary_pdf(run: &Run) -> Vec<u8> {
    let mut pdf = Pdf::new();
    let tree = Ref::new(2);
    let page_id = Ref::new(3);
    let content_id = Ref::new(4);
    let body = Ref::new(5);
    let strong = Ref::new(6);
    pdf.catalog(Ref::new(1)).pages(tree);
    pdf.pages(tree).kids([page_id]).count(1);
    {
        let mut page = pdf.page(page_id);
        page.parent(tree)
            .media_box(Rect::new(0.0, 0.0, 595.0, 842.0))
            .contents(content_id);
        page.resources()
            .fonts()
            .pair(BODY, body)
            .pair(STRONG, strong);
    }
    pdf.type1_font(body).base_font(Name(b"Helvetica"));
    pdf.type1_font(strong).base_font(Name(b"Helvetica-Bold"));

    let mut content = Content::new();
    content
        .set_fill_rgb(NAVY.0, NAVY.1, NAVY.2)
        .rect(0.0, 719.0, 595.0, 123.0)
        .fill_nonzero();
    text(&mut content, 41.0, 797.0, 15.0, WHITE, STRONG, "BEACON");
    text(
        &mut content,
        40.0,
        756.0,
        28.0,
        WHITE,
        STRONG,
        "Clearing report",
    );
    let result = &run.result;
    let unit = run.inputs.manifest.network.unit;
    text(
        &mut content,
        40.0,
        681.0,
        12.0,
        SLATE,
        BODY,
        "Unpaid obligations",
    );
    text(
        &mut content,
        39.0,
        645.0,
        28.0,
        TEAL,
        STRONG,
        &format!("{unit} {}", amount(result.total_shortfall)),
    );
    let defaulted = result
        .institutions
        .iter()
        .filter(|row| row.defaulted)
        .count();
    let facts = [
        format!(
            "Payments made {} of {} {unit}",
            amount(result.total_paid),
            amount(result.total_nominal)
        ),
        format!(
            "Institutions in default {defaulted} of {}",
            result.institutions.len()
        ),
        format!("Known by {}", run.inputs.as_of.to_rfc3339()),
        format!("Data type {}", run.inputs.manifest.data_kind),
        format!(
            "{} in {} rounds. Largest solver error {:.3e} {unit}.",
            if result.converged {
                "Settled"
            } else {
                "Did not settle"
            },
            result.iterations,
            result.residual_max_abs
        ),
    ];
    for (index, line) in facts.iter().enumerate() {
        text(
            &mut content,
            40.0,
            606.0 - index as f32 * 19.0,
            11.0,
            NAVY,
            BODY,
            line,
        );
    }
    let mut ranked: Vec<_> = result.institutions.iter().collect();
    ranked.sort_unstable_by(|a, b| {
        b.shortfall
            .total_cmp(&a.shortfall)
            .then_with(|| a.institution.cmp(&b.institution))
    });
    let ranked = &ranked[..ranked.len().min(12)];
    text(
        &mut content,
        40.0,
        483.0,
        15.0,
        NAVY,
        STRONG,
        "Largest unpaid amounts",
    );
    for (x, label) in [(40.0, "Institution"), (267.0, "Paid"), (391.0, "Unpaid")] {
        text(&mut content, x, 450.0, 10.0, SLATE, STRONG, label);
    }
    for (index, row) in ranked.iter().enumerate() {
        let y = 430.0 - index as f32 * 17.0;
        let label = if row.institution.len() > 29 {
            format!("{}...", &row.institution[..26])
        } else {
            row.institution.clone()
        };
        text(&mut content, 40.0, y, 10.0, NAVY, BODY, &label);
        text(&mut content, 267.0, y, 10.0, NAVY, BODY, &amount(row.paid));
        text(
            &mut content,
            391.0,
            y,
            10.0,
            NAVY,
            BODY,
            &amount(row.shortfall),
        );
    }
    text(
        &mut content,
        40.0,
        187.0,
        10.0,
        SLATE,
        BODY,
        "The workbook contains all institutions and obligations. Amounts use the currency above.",
    );
    text(
        &mut content,
        40.0,
        151.0,
        11.0,
        NAVY,
        STRONG,
        "Run evidence",
    );
    text(&mut content, 40.0, 130.0, 9.0, SLATE, BODY, "Input SHA-256");
    text(
        &mut content,
        40.0,
        115.0,
        9.0,
        NAVY,
        BODY,
        &run.certificate.input_digest,
    );
    text(
        &mut content,
        40.0,
        94.0,
        9.0,
        SLATE,
        BODY,
        "Scenario SHA-256",
    );
    text(
        &mut content,
        40.0,
        79.0,
        9.0,
        NAVY,
        BODY,
        &run.scenario_digest,
    );
    text(
        &mut content,
        40.0,
        45.0,
        9.0,
        SLATE,
        BODY,
        "Replay the calculation using result.json in this folder.",
    );
    pdf.stream(content_id, &content.finish());
    pdf.finish()
}

fn text(
    content: &mut Content,
    x: f32,
    y: f32,
    size: f32,
    (r, g, b): (f32, f32, f32),
    font: Name<'_>,
    text: &str,
) {
    content
        .set_fill_rgb(r, g, b)
        .begin_text()
        .set_font(font, size)
        .next_line(x, y)
        .show(Str(text.as_bytes()))
        .end_text();
}

fn amount(value: f64) -> String {
    if value != 0.0 && !(0.001..1e10).contains(&value.abs()) {
        format!("{value:.5e}")
    } else {
        format!("{value:.3}")
    }
}
