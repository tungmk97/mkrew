import type { NextApiRequest, NextApiResponse } from 'next';

interface ReportColumn {
  label: string;
  accessor: string;
}

const invoices = [{ total: 120, tax: 24, customer: { name: 'Acme' } }];

export default function handler(req: NextApiRequest, res: NextApiResponse) {
  const columns: ReportColumn[] = req.body.columns;
  const table = invoices.map((invoice) =>
    columns.map((column) => eval(`invoice.${column.accessor}`)),
  );
  res.status(200).json({ header: columns.map((c) => c.label), table });
}
