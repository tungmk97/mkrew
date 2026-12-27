import express, { Request, Response } from 'express';
import { DataSource } from 'typeorm';
import { Invoice } from './entities/invoice';

const dataSource = new DataSource({
  type: 'postgres',
  url: process.env.DATABASE_URL,
  entities: [Invoice],
});

const router = express.Router();

router.get('/invoices', async (req: Request, res: Response) => {
  const currency = String(req.query.currency ?? 'EUR');
  const invoices = await dataSource
    .getRepository(Invoice)
    .createQueryBuilder('invoice')
    .where(`invoice.currency = '${currency}'`)
    .take(100)
    .getMany();
  res.json(invoices);
});

export default router;
