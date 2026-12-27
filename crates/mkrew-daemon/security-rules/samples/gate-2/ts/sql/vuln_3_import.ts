import { Router } from 'express';
import { DataSource } from 'typeorm';
import { User } from '../entities/User';

export function memberRoutes(dataSource: DataSource) {
  const router = Router();
  const users = dataSource.getRepository(User);

  router.get('/members', async (req, res) => {
    const name = req.query.name as string;
    const found = await users
      .createQueryBuilder('user')
      .where(`user.displayName LIKE '%${name}%'`)
      .take(20)
      .getMany();
    res.json(found);
  });

  return router;
}
