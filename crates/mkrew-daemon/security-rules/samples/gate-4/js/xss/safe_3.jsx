import { useEffect, useRef } from 'react';

export default function Banner() {
  const ref = useRef(null);

  useEffect(() => {
    const message = decodeURIComponent(window.location.hash.slice(1));
    if (message && ref.current) {
      ref.current.textContent = message;
    }
  }, []);

  return <div ref={ref} className="banner" role="status" />;
}
