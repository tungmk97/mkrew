import React from 'react';

function sameOriginTarget(raw) {
  const url = new URL(raw ?? '/', window.location.origin);
  return url.origin === window.location.origin ? url.href : '/';
}

export default function ContinueButton() {
  const handleClick = () => {
    const params = new URLSearchParams(window.location.search);
    window.location.assign(sameOriginTarget(params.get('returnTo')));
  };

  return (
    <button type="button" onClick={handleClick}>
      Continue
    </button>
  );
}
