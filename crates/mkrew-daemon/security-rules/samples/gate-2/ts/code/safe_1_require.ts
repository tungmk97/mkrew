const express = require('express') as typeof import('express');
const { z } = require('zod') as typeof import('zod');

export const rules = express.Router();

const Rule = z.object({
  field: z.enum(['total', 'items', 'weight']),
  comparator: z.enum(['gt', 'lt', 'eq']),
  value: z.number(),
});

const comparators = {
  gt: (a: number, b: number) => a > b,
  lt: (a: number, b: number) => a < b,
  eq: (a: number, b: number) => a === b,
};

rules.post('/check', express.json(), (req, res) => {
  const cart = { total: 80, items: 3, weight: 12 };
  try {
    const { field, comparator, value } = Rule.parse(req.body);
    res.json({ matches: comparators[comparator](cart[field], value) });
  } catch {
    res.status(400).json({ error: 'invalid rule' });
  }
});
