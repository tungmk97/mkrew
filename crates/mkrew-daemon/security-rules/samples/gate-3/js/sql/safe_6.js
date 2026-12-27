import { data } from 'react-router';
import Database from 'better-sqlite3';

const db = new Database('app.db');
const byArticle = db.prepare('SELECT author, body FROM comments WHERE article_id = ?');

export async function loader({ params }) {
  const comments = byArticle.all(params.articleId);
  return data({ comments });
}
