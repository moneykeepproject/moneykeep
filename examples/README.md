# Examples and test fixtures

Every file here records its origin. Only fixtures the team created itself, or whose
licence allows use as test data, may be added.

| File | Origin | Licence |
|---|---|---|
| — | — | — |

## Import fixtures (Phase 2a)

All files under `fixtures/` were created by the MoneyKeep implementer, synthetic. They
contain invented payees and amounts and were written by hand for the acceptance tests;
nothing was downloaded or copied from any bank, product or other project.

| File | Origin | Used by |
|---|---|---|
| `fixtures/qif/bank-three.qif` | created by the MoneyKeep implementer, synthetic | import-qif AT1, pipeline AT1/AT2 |
| `fixtures/qif/splits.qif` | created by the MoneyKeep implementer, synthetic | import-qif AT5 |
| `fixtures/qif/two-accounts.qif` | created by the MoneyKeep implementer, synthetic | import-qif AT8 |
| `fixtures/qif/investment.qif` | created by the MoneyKeep implementer, synthetic | import-qif AT9 |
| `fixtures/qif/no-final-caret.qif` | created by the MoneyKeep implementer, synthetic | import-qif AT10 |
| `fixtures/qif/utf8-bom.qif` | created by the MoneyKeep implementer, synthetic | import-qif AT7 |
| `fixtures/qif/cp1252.qif` | created by the MoneyKeep implementer, synthetic (Windows-1252 bytes) | import-qif AT7 |
| `fixtures/qif/dmy.qif` | created by the MoneyKeep implementer, synthetic | import-qif AT2 |
| `fixtures/qif/categories-only.qif` | created by the MoneyKeep implementer, synthetic | import-qif edge case |
| `fixtures/csv/basic.csv` | created by the MoneyKeep implementer, synthetic | import-csv AT1, AT7, AT8 |
| `fixtures/csv/preamble-split-balance.csv` | created by the MoneyKeep implementer, synthetic | import-csv AT3, AT6, AT9 |
| `fixtures/csv/type-column.csv` | created by the MoneyKeep implementer, synthetic | import-csv AT4 |
| `fixtures/csv/decimal-comma.csv` | created by the MoneyKeep implementer, synthetic | import-csv AT5 |
