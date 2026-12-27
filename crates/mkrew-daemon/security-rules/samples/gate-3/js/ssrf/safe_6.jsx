'use client';

import { useState } from 'react';
import useSWR from 'swr';

const fetcher = (url) => fetch(url).then((res) => res.json());

export default function UserSearch() {
  const [term, setTerm] = useState('');
  const { data } = useSWR(term ? `/api/users?q=${encodeURIComponent(term)}` : null, fetcher);

  return (
    <div>
      <input value={term} onChange={(event) => setTerm(event.target.value)} />
      <ul>
        {data?.users.map((user) => (
          <li key={user.id}>{user.name}</li>
        ))}
      </ul>
    </div>
  );
}
