# Connect a CSV or JSON data source

Open **Monitoring → Your data sources** on the Mac or **Data sources → Connect a CSV or JSON feed** in the browser. Choose **Use Treasury Bills settings** to start from the US Treasury's monthly average interest rate on Treasury bills. The series reports the average rate on outstanding bills in percent. Its record dates are month ends, so the connector leaves publication time unknown. [Source and data dictionary](https://fiscaldata.treasury.gov/datasets/average-interest-rates-treasury-securities/)

**Preview source** checks the response and displays the selected row count, date range, blank values and a sample. It leaves the workspace untouched. Save the preview to start tracking that series. Future refreshes preserve the first receipt of unchanged values. A change to a value or reported publication time creates a new revision. Use a UTC cutoff to see the values the workspace could verify by then. Save CSV or JSON, or keep the series and its revisions in a workspace backup.

## Set up another source

- Enter a complete HTTPS download address for a CSV file or JSON endpoint. Narrow it to the time window and fields you need. Each request reads one response of up to 2 MiB and 20,000 source rows. Use the provider's own query controls if its API returns multiple pages. [Treasury API query controls](https://fiscaldata.treasury.gov/api-documentation/)
- Give the source an ID, provider and series key. Select the values' unit and frequency. Set the number of days after which the latest nonblank value should be marked stale. A change to the saved series definition needs its own ID.
- Map the date and numeric value fields. Use dates such as `2026-10-31`. Monthly, quarterly and annual series use period-end dates. For JSON, use the path to the list, such as `/data`, or leave it blank for a list at the top level.
- To select one series from a mixed response, choose a field and exact value. If the provider returns a unit field, enter its expected text. A missing required field, duplicate selected date, nonfinite value, incompatible period or mismatched unit rejects the entire check. Blank values remain unavailable. The preview counts unreported months, quarters or years inside the covered dates. Daily series use the reported dates because providers can follow different trading calendars.
- If the response supplies a publication timestamp, map its field. Use a timestamp with a UTC offset. The workspace also records when it received and certified the response. A missing publication time leaves the local receipt and certification as the evidence for historical availability.
- Enter a bearer token or `X-API-Key` only when the provider needs one. The next online request uses that key. The source settings and backup omit it. The browser needs the provider to permit cross-origin requests. **Preview a downloaded file** checks the same format offline when the provider offers a separate download.

The original custom adapter accepted public HTTPS endpoints and an optional key or bearer token. Its indicator path loaded date/value rows from a fixed list or top-level array and converted parsing failures to missing values. The Rust workflow preserves the custom connection and adds an explicit field map, incompatible-row refusals, and auditable revisions. It tracks one numeric series per configuration. Converting a provider's multi-column trade or price history requires defining a series for each field. Links to source information retain the provider's context and conditions. [Pinned custom adapter](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/plugins/custom_api_plugin.py)

## Command line and local assistants

Use the bundled `beacon` command with the same settings as the app.

```sh
beacon source treasury-template > treasury-source.json
beacon source preview treasury-source.json
beacon source add treasury-source.json
beacon source refresh treasury-bills-average-rate
beacon source show treasury-bills-average-rate --cutoff 2026-12-01 --csv
```

Add `--file` to preview or save a response you downloaded. To authenticate a command, give the variable name to `--bearer-env` or `--api-key-env`. Local assistants with an authorized monitoring workspace can discover saved IDs with `monitor_list_sources` and inspect them with `monitor_source_as_of`. Grant monitoring changes to allow `monitor_refresh_source` by saved ID. Browser connections can keep the output in the workspace and export it for a calculation or another assistant.
