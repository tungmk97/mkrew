import express from 'express';
import { resolve } from 'node:path';

const app = express();
const REPORTS = resolve('storage/reports');

const locate = ({ year, file }) => resolve(REPORTS, year, file);

app.get('/reports/:year', (req, res, next) => {
  const target = locate({ year: req.params.year, file: req.query.file });

  res.sendFile(target, (err) => {
    if (err) next(err);
  });
});

export default app;
