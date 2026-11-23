interface P {
  size?: number;
  className?: string;
}

const base = (size: number) => ({
  width: size,
  height: size,
  viewBox: "0 0 24 24",
  fill: "none",
  stroke: "currentColor",
  strokeWidth: 1.6,
  strokeLinecap: "round" as const,
  strokeLinejoin: "round" as const,
});

/** 充电闪电徽标：叠在设备图标角上，随图标一起着色 */
export const BoltIcon = ({ size = 8, className }: P) => (
  <svg
    width={size}
    height={size}
    viewBox="0 0 24 24"
    className={className}
    fill="currentColor"
    stroke="none"
  >
    <path d="M13.5 2 3.8 14.2h6.1L8.6 22l9.8-12.4h-6.2z" />
  </svg>
);

export const MouseIcon = ({ size = 22, className }: P) => (
  <svg {...base(size)} className={className}>
    <rect x="6.5" y="2.5" width="11" height="19" rx="5.5" />
    <path d="M12 6.5v3.5" />
  </svg>
);

export const KeyboardIcon = ({ size = 22, className }: P) => (
  <svg {...base(size)} className={className}>
    <rect x="2" y="6" width="20" height="12" rx="2.5" />
    <path d="M6 10h.01M10 10h.01M14 10h.01M18 10h.01M6 13.5h.01M18 13.5h.01M9 15.5h6" />
  </svg>
);

export const HeadsetIcon = ({ size = 22, className }: P) => (
  <svg {...base(size)} className={className}>
    <path d="M4 13v-1a8 8 0 0 1 16 0v1" />
    <rect x="2.5" y="13" width="4.5" height="7" rx="2" />
    <rect x="17" y="13" width="4.5" height="7" rx="2" />
  </svg>
);

export const GamepadIcon = ({ size = 22, className }: P) => (
  <svg {...base(size)} className={className}>
    <path d="M7 7h10a5 5 0 0 1 5 5v4a3 3 0 0 1-5.5 1.7L15 16H9l-1.5 1.7A3 3 0 0 1 2 16v-4a5 5 0 0 1 5-5Z" />
    <path d="M8 10.5v3M6.5 12h3M15.5 11.5h.01M17.5 13.5h.01" />
  </svg>
);

export const SpeakerIcon = ({ size = 22, className }: P) => (
  <svg {...base(size)} className={className}>
    <rect x="5" y="2.5" width="14" height="19" rx="3" />
    <circle cx="12" cy="15" r="3.5" />
    <circle cx="12" cy="7" r="1.5" />
  </svg>
);

export const PenIcon = ({ size = 22, className }: P) => (
  <svg {...base(size)} className={className}>
    <path d="M12 2.5 17 9v11.5H7V9Z" />
    <path d="M10 15h4" />
  </svg>
);

export const BoxIcon = ({ size = 22, className }: P) => (
  <svg {...base(size)} className={className}>
    <path d="M3.5 7.5 12 3l8.5 4.5v9L12 21l-8.5-4.5Z" />
    <path d="M3.5 7.5 12 12l8.5-4.5M12 12v9" />
  </svg>
);

export const RefreshIcon = ({ size = 18, className }: P) => (
  <svg {...base(size)} className={className}>
    <path d="M20 12a8 8 0 1 1-2.6-5.9" />
    <path d="M20 4v4.5h-4.5" />
  </svg>
);

export const PinIcon = ({ size = 16, className }: P) => (
  <svg {...base(size)} className={className}>
    <path d="M9 3.5h6l-1 5 3.5 3.5H6.5L10 8.5Z" />
    <path d="M12 12v8.5" />
  </svg>
);

export const GearIcon = ({ size = 18, className }: P) => (
  <svg {...base(size)} className={className}>
    <circle cx="12" cy="12" r="3.2" />
    <path d="M12 2.8v2.4M12 18.8v2.4M4.9 4.9l1.7 1.7M17.4 17.4l1.7 1.7M2.8 12h2.4M18.8 12h2.4M4.9 19.1l1.7-1.7M17.4 6.6l1.7-1.7" />
  </svg>
);

export const GridIcon = ({ size = 18, className }: P) => (
  <svg {...base(size)} className={className}>
    <rect x="3" y="3" width="7.5" height="7.5" rx="1.8" />
    <rect x="13.5" y="3" width="7.5" height="7.5" rx="1.8" />
    <rect x="3" y="13.5" width="7.5" height="7.5" rx="1.8" />
    <rect x="13.5" y="13.5" width="7.5" height="7.5" rx="1.8" />
  </svg>
);

export const TerminalIcon = ({ size = 22, className }: P) => (
  <svg {...base(size)} className={className}>
    <rect x="2.5" y="4" width="19" height="16" rx="2.5" />
    <path d="M7 10l2.5 2L7 14M12.5 14.5h4.5" />
  </svg>
);

export const InfoIcon = ({ size = 18, className }: P) => (
  <svg {...base(size)} className={className}>
    <circle cx="12" cy="12" r="9" />
    <path d="M12 11v5.5M12 7.8h.01" />
  </svg>
);

export const BatteryGlyph = ({ size = 18, className }: P) => (
  <svg {...base(size)} className={className}>
    <rect x="2.5" y="7.5" width="16" height="9" rx="2.5" />
    <path d="M21 10.5v3" />
  </svg>
);

export const deviceIcon = (kind: string, size = 22, className?: string) => {
  switch (kind) {
    case "mouse":
      return <MouseIcon size={size} className={className} />;
    case "keyboard":
      return <KeyboardIcon size={size} className={className} />;
    case "headset":
      return <HeadsetIcon size={size} className={className} />;
    case "gamepad":
      return <GamepadIcon size={size} className={className} />;
    case "speaker":
      return <SpeakerIcon size={size} className={className} />;
    case "pen":
      return <PenIcon size={size} className={className} />;
    default:
      return <BoxIcon size={size} className={className} />;
  }
};
