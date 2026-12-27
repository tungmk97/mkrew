import React, { FormEvent } from 'react';
import { useSearchParams } from 'react-router-dom';
import { signIn } from '../api/auth';

export default function LoginForm(): JSX.Element {
  const [params] = useSearchParams();

  async function onSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    await signIn(new FormData(event.currentTarget));
    const from = params.get('from');
    window.location.href = from?.startsWith('/') ? from : '/home';
  }

  return (
    <form onSubmit={onSubmit}>
      <input name="email" type="email" required />
      <input name="password" type="password" required />
      <button type="submit">Sign in</button>
    </form>
  );
}
