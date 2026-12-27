import { data } from 'react-router';
import Database from 'better-sqlite3';

const db = new Database('app.db');

export async function loader({ params }) {
  const { articleId } = params;
  if (!/^\d+/.test(articleId)) {
    throw data('Not found', { status: 404 });
  }
  const comments = db
    .prepare(`SELECT author, body FROM comments WHERE article_id = ${articleId}`)
    .all();
  return data({ comments });
}
