import React from "react";

export function Firefly() {
  return (
    <svg viewBox="0 0 64 64" width="32" height="32" aria-hidden="true">
      <path fill="#9977ff" d="M2 8L28 19 30 36 8 26ZM28 40L5 32 12 49Z" />
      <path fill="#c9b8ff" d="M62 8L36 19 34 36 56 26ZM36 40L59 32 52 49Z" />
      <path fill="#dbfd83" d="M32 42L39 49 32 62 25 49Z" />
    </svg>
  );
}

export function Landscape() {
  return (
    <svg
      className="sky"
      viewBox="0 0 640 300"
      aria-hidden="true"
      preserveAspectRatio="xMaxYMid slice"
    >
      <defs>
        <radialGradient id="aura">
          <stop stopColor="#a386ff" stopOpacity=".42" />
          <stop offset="1" stopColor="#684cef" stopOpacity="0" />
        </radialGradient>
        <radialGradient id="light">
          <stop stopColor="#deff78" />
          <stop offset=".14" stopColor="#dfff99" stopOpacity=".65" />
          <stop offset="1" stopColor="#c7ff62" stopOpacity="0" />
        </radialGradient>
      </defs>
      <ellipse cx="435" cy="155" rx="290" ry="205" fill="url(#aura)" />
      {Array.from({ length: 92 }, (_, i) => (
        <circle
          key={i}
          cx={(i * 271) % 640}
          cy={(i * i * 31) % 227}
          r={i % 5 === 0 ? 1.1 : 0.6}
          fill="#e5dcff"
          opacity={0.25 + (i % 4) * 0.15}
        />
      ))}
      <g stroke="#c7b8ff" opacity=".19" fill="none">
        <circle cx="432" cy="133" r="80" />
        <circle cx="432" cy="133" r="115" strokeDasharray="3 6" />
        <ellipse
          cx="432"
          cy="133"
          rx="181"
          ry="43"
          transform="rotate(-19 432 133)"
        />
      </g>
      {Array.from({ length: 26 }, (_, i) => (
        <path
          key={i}
          d={`M0 ${180 + i * 4} Q130 ${95 + i * 6} 310 ${200 + i * 4} T640 ${122 + i * 6}`}
          fill="none"
          stroke="#b29aff"
          strokeOpacity=".29"
        />
      ))}
      {Array.from({ length: 20 }, (_, i) => (
        <path
          key={i}
          d={`M0 ${282 + i * 2} Q160 ${291 + i * 4} 310 ${226 + i * 4} T640 ${244 + i * 4}`}
          fill="none"
          stroke="#9280ff"
          strokeOpacity=".45"
        />
      ))}
      {[
        [307, 153],
        [559, 74],
        [381, 211],
        [500, 191],
        [268, 88],
        [594, 160],
      ].map(([x, y]) => (
        <g key={x}>
          <circle cx={x} cy={y} r="17" fill="url(#light)" />
          <circle cx={x} cy={y} r="2" fill="#f1ffbb" />
        </g>
      ))}
      <circle cx="432" cy="179" r="58" fill="url(#light)" />
      <g transform="translate(364 60) scale(4.25)">
        <Firefly />
      </g>
    </svg>
  );
}
