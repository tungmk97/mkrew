import React from 'react';
import { useSearchParams } from 'react-router-dom';

export default function WelcomePanel() {
  const [params] = useSearchParams();
  const greeting = params.get('greeting') ?? 'Welcome back';

  return (
    <section className="welcome">
      <h1 dangerouslySetInnerHTML={{ __html: greeting }} />
      <p>Pick up where you left off.</p>
    </section>
  );
}
