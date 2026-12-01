export const selection = { from: "2021-09-01", through: "2023-08-31", markets: ["us", "euro_area"] };
export const stressDay = "2023-03-15";
const incomplete = "2023-03-16";
const contingency = "2023-03-17";
const generationStart = Date.parse(selection.from);

function sessions(from, through) {
  const days = [];
  for (let time = Date.parse(from); time <= Date.parse(through); time += 86_400_000) {
    const date = new Date(time);
    if (date.getUTCDay() === 0 || date.getUTCDay() === 6) continue;
    days.push([date.toISOString().slice(0, 10), (time - generationStart) / 86_400_000]);
  }
  return days;
}

const ecbColumns = ["KEY", "TIME_PERIOD", "OBS_VALUE", "OBS_STATUS", "CONF_STATUS", "UNIT_MEASURE", "UNIT_MULT"];

export function providerFixture(url) {
  if (url.hostname === "markets.newyorkfed.org") {
    const parsed = (query) => {
      const [month, day, year] = url.searchParams.get(query).split("/");
      return [year, month, day].join("-");
    };
    const secured = url.pathname.includes("/secured/");
    const refRates = sessions(parsed("startDate"), parsed("endDate")).flatMap(([effectiveDate, index]) => {
      const rate = 1 + (index % 29) / 20 + (effectiveDate >= "2023-03-15" ? 1 : 0);
      const change = effectiveDate === stressDay ? 2.0 : 0;
      if (secured) return [
        { type: "SOFR", effectiveDate, percentRate: rate + change, percentPercentile25: rate - .02,
          percentPercentile99: rate + .10 + change * 2, volumeInBillions: 1600 + index % 27 },
        { type: "TGCR", effectiveDate, percentRate: rate + change / 2 },
      ];
      if (effectiveDate === incomplete) return [];
      return [
        { type: "EFFR", effectiveDate, percentRate: rate, percentPercentile25: rate,
          percentPercentile99: rate + 0.07 + change / 2 },
        { type: "OBFR", effectiveDate, percentRate: rate + (index % 2) / 100 },
      ];
    });
    return { contentType: "application/json", body: JSON.stringify({ refRates }) };
  }
  const funding = url.pathname.includes("/EST/");
  const csv = sessions(url.searchParams.get("startPeriod"), url.searchParams.get("endPeriod"))
    .flatMap(([day, index]) => {
      const policy = day >= stressDay ? 3.5 : 2.5;
      if (!funding) return [["FM.D.U2.EUR.4F.KR.DFR.LEV", day, policy, "A", "F", "PCPA", 0]];
      return [
        ["WT", policy - (7 + index % 3) / 100, "PC", 0],
        ["R25", policy - 0.08, "PC", 0], ["R75", policy - 0.045, "PC", 0],
        ["TT", 40000 + index % 72, "EUR", 6], ["NB", 22 + index % 4, "_Z", 0],
        ["VL", 49 + index % 3, "PC", 0], ["CM", Number(day === contingency), "_Z", 0],
      ].map(([key, value, unit, multiplier]) => ["EST.B.EU000A2X2A25." + key, day, value, "A", "F", unit, multiplier]);
    });
  return { contentType: "text/csv", body: [funding ? ecbColumns : ["KEY", "TIME_PERIOD", "OBS_VALUE", "OBS_STATUS", "OBS_CONF", "UNIT", "UNIT_MULT"], ...csv].map((row) => row.join(",")).join("\n") };
}

export async function mockFunding(context, requests, fixture = providerFixture) {
  const serve = async (route) => {
    const endpoint = new URL(route.request().url());
    assertPublicRequest(route.request());
    requests.push(endpoint);
    await route.fulfill({ headers: { "Access-Control-Allow-Origin": "*" }, ...fixture(endpoint) });
  };
  await context.route("https://markets.newyorkfed.org/api/rates/**", serve);
  await context.route("https://data-api.ecb.europa.eu/service/data/**", serve);
}

function assertPublicRequest(request) {
  const headers = request.headers();
  if ("cookie" in headers || "authorization" in headers) {
    throw new Error("Funding collection sent credentials to a public provider");
  }
}
