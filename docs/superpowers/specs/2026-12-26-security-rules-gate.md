# Security rules: quality gate

Plan: `docs/superpowers/plans/2026-12-26-security-scan-2-rules.md`. Spec: `docs/superpowers/specs/2026-12-26-security-scan-design.md`, section 8.6.

## Round 1: RETRY

The limits are: at least 80% found per language, at least 2 of 4 per category, at most 10% of the safe files flagged per language.
The rules were frozen at tree `890eeb594a6daa7681a8d62a9591cebc0276f051` before `gate-1` was written.

| Language | Category | Found | Safe flagged |
|---|---|---|---|
| js | code | 3/4 | 0/4 |
| js | command | 4/4 | 0/4 |
| js | path | 4/4 | 1/4 |
| js | redirect | 4/4 | 2/4 |
| js | sql | 4/4 | 1/4 |
| js | ssrf | 3/4 | 0/4 |
| js | xss | 3/4 | 0/4 |
| ts | code | 4/4 | 0/4 |
| ts | command | 3/4 | 0/4 |
| ts | path | 4/4 | 3/4 |
| ts | redirect | 3/4 | 1/4 |
| ts | sql | 2/4 | 0/4 |
| ts | ssrf | 2/4 | 1/4 |
| ts | xss | 4/4 | 0/4 |
| js | all | 25/28 | 4/28 |
| ts | all | 22/28 | 5/28 |

JavaScript found 25 of 28 (89%) and flagged 4 of 28 (14%).
TypeScript found 22 of 28 (79%) and flagged 5 of 28 (18%).
Three limits are missed: found for TypeScript, and flagged for both languages.

| File | Result | Cause |
|---|---|---|
| `js/code/vuln_4_import.js` | missed | the data goes through a class field and then a `reduce` callback; the rule lost it there |
| `js/ssrf/vuln_2_require.js` | missed | the host arrives in an object that is spread into the request options |
| `js/xss/vuln_4_import.js` | missed | Fastify sends the returned string as HTML; the rule only knew `send` calls |
| `ts/command/vuln_1_require.ts` | missed | `exec` was renamed through `util.promisify` |
| `ts/redirect/vuln_4_import.tsx` | missed | `useSearchParams` is read inside a nested function, where the data is lost |
| `ts/sql/vuln_3_import.ts` | missed | the TypeORM query builder `where` was not a known SQL call |
| `ts/sql/vuln_4_import.ts` | missed | `pool.request().query` was not known, and an inline type cast `as { ... }` drops the data |
| `ts/ssrf/vuln_2_require.ts` | missed | the rule trusted `CONSTANT + input`, but without a slash the input can change the host |
| `ts/ssrf/vuln_4_import.ts` | missed | `axios.create({ baseURL })` was not a known request call |
| `js/path/safe_1_require.js` | flagged | `root` is in an options variable, not written in the `sendFile` call |
| `js/redirect/safe_2_require.js` | flagged | the origin check is a `? :` expression, not an `if` |
| `js/redirect/safe_4_import.jsx` | flagged | the same `? :` origin check |
| `js/sql/safe_4_import.js` | flagged | only the number of values shapes the SQL (`$1, $2`) |
| `ts/path/safe_2_require.ts` | flagged | a file stream as the response body was taken for HTML |
| `ts/path/safe_3_import.ts` | flagged | the folder check is in a helper function |
| `ts/path/safe_4_import.ts` | flagged | the allowlist check is in a helper function |
| `ts/redirect/safe_3_import.ts` | flagged | `request.url` as the base of `new URL` was taken for the target |
| `ts/ssrf/safe_2_require.ts` | flagged | `searchParams.set` marked the whole address as untrusted |

## Both rule sets together

On `gate-1`, Mkrew's rules and the free set together flag 12 of 56 safe files (21%).
Mkrew's rules alone flag 9, and the free set alone flags 3 (5%).
The free set alone finds 12 of the 56 vulnerable files. Together with Mkrew's rules it adds one.

## How the samples were made

One agent wrote the 112 files and a second one checked the labels.
Neither opened the rules, the practice samples or the plan; both transcripts were checked.
Two samples were corrected before the score: `js/ssrf/vuln_2_require.js` had a wrong label, and `ts/xss/vuln_2_require.ts` depended on an old library version.

These numbers count for these samples only and are not a detection rate.
