import { useState } from 'react';
import { useSearchParams } from 'react-router-dom';
import { authenticate } from '../api/auth';

export default function LoginForm() {
  const [params] = useSearchParams();
  const [password, setPassword] = useState('');

  async function handleSubmit(event) {
    event.preventDefault();
    await authenticate(password);
    const next = params.get('next') ?? '/';
    const local = next.startsWith('/') && !next.startsWith('//');
    window.location.assign(local ? next : '/');
  }

  return (
    <form onSubmit={handleSubmit}>
      <input type="password" value={password} onChange={(e) => setPassword(e.target.value)} />
      <button type="submit">Sign in</button>
    </form>
  );
}
