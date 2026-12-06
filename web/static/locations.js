// Country flags for server locations. Labels come from web/regions.tsv ("Tokyo", "Dallas, US") or from
// older recordings; a label we can't place with confidence gets no flag rather than a guess.
(() => {
  "use strict";
  // One bundled SVG in /flags/ for each of these (Twemoji v14.0.2, CC-BY 4.0; see flags/LICENSE.txt).
  const SUPPORTED = new Set("AU BE BR CA CH CL CZ DE ES FI FR GB HK ID IL IN IT JP KR MX NL PL QA SA SE SG TH TW US ZA".split(" "));
  // Bare names: the reviewed Google Cloud names in web/region_data.py NAMES, plus the fixed labels older
  // collectors recorded for The Finals. Keys are lowercase.
  const NAMED = {
    bangkok: "TH", belgium: "BE", berlin: "DE", dammam: "SA", delhi: "IN", doha: "QA", finland: "FI",
    frankfurt: "DE", "hong kong": "HK", jakarta: "ID", johannesburg: "ZA", london: "GB", madrid: "ES",
    melbourne: "AU", milan: "IT", montreal: "CA", mumbai: "IN", netherlands: "NL", osaka: "JP", paris: "FR",
    queretaro: "MX", santiago: "CL", "sao paulo": "BR", seoul: "KR", singapore: "SG", stockholm: "SE",
    sydney: "AU", taiwan: "TW", "tel aviv": "IL", tokyo: "JP", toronto: "CA", turin: "IT", warsaw: "PL", zurich: "CH",
    japan: "JP", chile: "CL", brazil: "BR", poland: "PL", "czech republic": "CZ", "saudi arabia": "SA", india: "IN",
  };
  const clean = (label) => (typeof label === "string" && label.length <= 80 ? label.trim().replace(/\s+/g, " ") : "");

  /** ISO 3166-1 alpha-2 code for a location label, or null when unknown or ambiguous. */
  function countryCode(label) {
    const text = clean(label);
    if (!text) return null;
    // "City, CC" as written by the Vultr geofeed and the US Google Cloud names.
    const suffix = /^[^,]+, ?([A-Za-z]{2})$/.exec(text);
    if (suffix) { const code = suffix[1].toUpperCase(); return SUPPORTED.has(code) ? code : null; }
    if (text.includes(",")) return null;
    const lower = text.toLowerCase();
    if (Object.hasOwn(NAMED, lower)) return NAMED[lower];
    // Older Finals labels such as "US West" or "US East (S. Carolina)", and unnamed Google Cloud US regions.
    if (/^us (east|west|central)( \([^()]+\))?$/.test(lower) || /^us-[a-z]+[0-9]+$/.test(lower)) return "US";
    return null;
  }

  /** Local URL of the flag image, or null. Only whitelisted codes ever reach the path. */
  function flagUrl(label) {
    const code = countryCode(label);
    return code ? `/flags/${code.toLowerCase()}.svg` : null;
  }

  const api = Object.freeze({ countryCode, flagUrl, supported: Object.freeze([...SUPPORTED]) });
  if (typeof window !== "undefined") window.PlayScopeLocations = api;
  if (typeof module !== "undefined") module.exports = api;
})();
