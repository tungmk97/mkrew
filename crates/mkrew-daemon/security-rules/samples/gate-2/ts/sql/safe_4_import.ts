import type { NextApiRequest, NextApiResponse } from 'next';
import { Sequelize, DataTypes, Op } from 'sequelize';

const sequelize = new Sequelize(process.env.DATABASE_URL as string);
const Book = sequelize.define('Book', {
  title: DataTypes.STRING,
  isbn: DataTypes.STRING,
});

export default async function handler(req: NextApiRequest, res: NextApiResponse) {
  const search = String(req.query.search ?? '');
  const books = await Book.findAll({
    where: { title: { [Op.iLike]: `%${search}%` } },
    order: [['title', 'ASC']],
    limit: 30,
  });
  res.status(200).json(books);
}
