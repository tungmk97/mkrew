import { useEffect, useRef } from 'react';
import { useLocation } from 'react-router-dom';

export default function AnchorTitle() {
  const { hash } = useLocation();
  const heading = useRef(null);

  useEffect(() => {
    const section = decodeURIComponent(hash.slice(1));
    if (section && heading.current) {
      heading.current.innerHTML = `Section: ${section}`;
    }
  }, [hash]);

  return <h2 ref={heading}>Overview</h2>;
}
