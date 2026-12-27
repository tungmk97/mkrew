import express from 'express';

const app = express();

const rows = [
  { qty: 3, price: 12.5 },
  { qty: 1, price: 99 },
];

const compileColumn = (formula) => new Function('row', `return (${formula});`);

app.get('/sheet', (req, res) => {
  const formula = req.query.formula ?? 'row.qty * row.price';
  const column = compileColumn(formula);
  res.json(rows.map((row) => ({ ...row, computed: column(row) })));
});

export default app;
