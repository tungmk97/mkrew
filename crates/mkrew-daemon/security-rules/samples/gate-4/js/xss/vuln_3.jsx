import { useEffect, useRef } from 'react';

const stripScripts = (markup) => markup.replace(/<script[\s\S]*?>[\s\S]*?<\/script>/gi, '');

export default function Banner() {
  const ref = useRef(null);

  useEffect(() => {
    const message = decodeURIComponent(window.location.hash.slice(1));
    if (message && ref.current) {
      ref.current.innerHTML = stripScripts(message);
    }
  }, []);

  return <div ref={ref} className="banner" role="status" />;
}
