# Review checklist

1. Can a caller learn that a case they may not see exists (status code, count, list, link, analytics, webhook)?
2. Does every tenant statement run inside `db::begin`, with values bound?
3. Is the change audited in its own transaction, without case content in the detail?
4. Is a new table row-secured and granted? Is a new migration a new file (after the first release)?
5. Are lists bounded?
6. Do spec §14 and `CHANGELOG.md` say what is not built or not tested?
