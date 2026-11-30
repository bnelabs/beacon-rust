# Monitoring fixtures

The fixtures reproduce the required provider fields and use synthetic observations. Header, dimension and unit codes reflect the published interfaces. The fixtures can be passed through the same certification paths as a live response.

- FRED observations and series metadata use independent JSON responses. [Observations](https://fred.stlouisfed.org/docs/api/fred/series_observations.html) · [Series](https://fred.stlouisfed.org/docs/api/fred/series.html)
- ECB and BIS responses use the providers' CSV formats. The two BIS fixtures share the same periods and differ in the final identity dimension. [ECB API](https://data.ecb.europa.eu/help/getting-data-web-services-sdmx-0) · [BIS series](https://data.bis.org/topics/CREDIT_GAPS)
