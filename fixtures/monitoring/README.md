# Monitoring fixtures

The fixtures reproduce the required provider fields and use synthetic observations. Header, dimension and unit codes reflect the published interfaces. The fixtures can be passed through the same certification paths as a live response.

- FRED observations and series metadata use independent JSON responses. [Observations](https://fred.stlouisfed.org/docs/api/fred/series_observations.html) · [Series](https://fred.stlouisfed.org/docs/api/fred/series.html)
- ECB and BIS responses use the providers' CSV formats. The two BIS fixtures share the same periods and differ in the final identity dimension. [ECB API](https://data.ecb.europa.eu/help/getting-data-web-services-sdmx-0) · [BIS series](https://data.bis.org/topics/CREDIT_GAPS)
The FDIC and World Bank JSON files are bounded public API responses collected on 30 November 2026. The FDIC file selects certificate 628 and domestic deposits from 30 November 2024 through 30 November 2026. The World Bank file selects United States bank credit to the private sector from World Development Indicators for 2016 through 2026. The selected World Bank series is CC BY 4.0. [FDIC API](https://api.fdic.gov/banks/docs/) · [World Bank series and licence](https://data.worldbank.org/indicator/FD.AST.PRVT.GD.ZS?locations=US)
