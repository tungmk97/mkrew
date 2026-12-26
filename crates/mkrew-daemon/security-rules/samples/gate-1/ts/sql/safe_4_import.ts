import express, { Request, Response } from 'express';
import { DataSource } from 'typeorm';
import { Employee } from './entities/employee';

const dataSource = new DataSource({
  type: 'mysql',
  url: process.env.DATABASE_URL,
  entities: [Employee],
});

const router = express.Router();

router.get('/employees', async (req: Request, res: Response) => {
  const department = String(req.query.department ?? '');
  const employees = await dataSource
    .getRepository(Employee)
    .createQueryBuilder('employee')
    .where('employee.department = :department', { department })
    .orderBy('employee.lastName', 'ASC')
    .getMany();
  res.json(employees);
});

export default router;
