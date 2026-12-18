import React from 'react';

interface IconProps {
  size?: number;
  className?: string;
}

const Svg: React.FC<IconProps & { children: React.ReactNode }> = ({
  size = 14,
  className,
  children,
}) => (
  <svg
    width={size}
    height={size}
    viewBox="0 0 16 16"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.5"
    strokeLinecap="round"
    strokeLinejoin="round"
    className={className}
    aria-hidden="true"
  >
    {children}
  </svg>
);

export const VmotionMonogram: React.FC<IconProps> = ({ size = 18, className }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" className={className} aria-hidden="true">
    <rect x="2" y="2" width="20" height="20" rx="6" fill="url(#vm-bg)" stroke="rgba(255,255,255,0.14)" strokeWidth="1" />
    <path d="M6.6 7.4L11.2 17.2L14.2 11.1" stroke="#F8FAFC" strokeWidth="2.1" strokeLinecap="round" strokeLinejoin="round" />
    <path d="M13.5 7.4L17.4 7.4L14.4 13.6" stroke="#38BDF8" strokeWidth="2.1" strokeLinecap="round" strokeLinejoin="round" />
    <circle cx="17.3" cy="16.4" r="1.7" fill="#E11D48" />
    <defs>
      <linearGradient id="vm-bg" x1="2" y1="2" x2="22" y2="22" gradientUnits="userSpaceOnUse">
        <stop stopColor="#1B2133" />
        <stop offset="1" stopColor="#0E111A" />
      </linearGradient>
    </defs>
  </svg>
);

export const PlayIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <polygon points="4.2,2.6 13.4,8 4.2,13.4" fill="currentColor" stroke="none" />
  </Svg>
);

export const PauseIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <rect x="3.5" y="2.6" width="3" height="10.8" rx="0.9" fill="currentColor" stroke="none" />
    <rect x="9.5" y="2.6" width="3" height="10.8" rx="0.9" fill="currentColor" stroke="none" />
  </Svg>
);

export const StepBackIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <line x1="3.5" y1="3.2" x2="3.5" y2="12.8" />
    <polygon points="12.5,3.2 6.2,8 12.5,12.8" fill="currentColor" stroke="none" />
  </Svg>
);

export const StepFwdIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <line x1="12.5" y1="3.2" x2="12.5" y2="12.8" />
    <polygon points="3.5,3.2 9.8,8 3.5,12.8" fill="currentColor" stroke="none" />
  </Svg>
);

export const LoopIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <path d="M12.5 5H5a2.5 2.5 0 0 0-2.5 2.5V8" />
    <polyline points="10.5,3 12.5,5 10.5,7" />
    <path d="M3.5 11H11a2.5 2.5 0 0 0 2.5-2.5V8" />
    <polyline points="5.5,9 3.5,11 5.5,13" />
  </Svg>
);

export const UndoIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <polyline points="5.5,3.5 2.5,6.5 5.5,9.5" />
    <path d="M3 6.5h7a3.5 3.5 0 1 1 0 7H7" />
  </Svg>
);

export const RedoIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <polyline points="10.5,3.5 13.5,6.5 10.5,9.5" />
    <path d="M13 6.5H6a3.5 3.5 0 1 0 0 7h3" />
  </Svg>
);

export const LockIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <rect x="3" y="7" width="10" height="7" rx="1.6" />
    <path d="M5.2 7V5a2.8 2.8 0 0 1 5.6 0v2" />
  </Svg>
);

export const UnlockIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <rect x="3" y="7" width="10" height="7" rx="1.6" />
    <path d="M5.2 7V5a2.8 2.8 0 0 1 5.2-1.4" />
  </Svg>
);

export const FolderIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <path d="M2 4.2A1.2 1.2 0 0 1 3.2 3h3l1.4 1.6H12.8A1.2 1.2 0 0 1 14 5.8v6A1.2 1.2 0 0 1 12.8 13H3.2A1.2 1.2 0 0 1 2 11.8z" />
  </Svg>
);

export const ExportIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <path d="M8 10V2.5" />
    <polyline points="4.5,6 8,2.5 11.5,6" />
    <path d="M2.5 10.5v2A1.5 1.5 0 0 0 4 14h8a1.5 1.5 0 0 0 1.5-1.5v-2" />
  </Svg>
);

export const DiffIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <path d="M5 3v10M2.5 5.5H7.5M2.5 10.5H7.5M10.5 5.5h3M12 4v3M10.5 11h3" />
  </Svg>
);

export const ScissorsIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <circle cx="4.5" cy="4.5" r="2" />
    <circle cx="4.5" cy="11.5" r="2" />
    <line x1="6.2" y1="5.8" x2="13.5" y2="12" />
    <line x1="6.2" y1="10.2" x2="13.5" y2="4" />
  </Svg>
);

export const CursorIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <polygon points="3,2 12.5,8.2 8.2,9 6.5,13.5" fill="currentColor" stroke="none" />
  </Svg>
);

export const BoxIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <rect x="2.5" y="2.5" width="11" height="11" rx="1.4" strokeDasharray="2.5 2" />
  </Svg>
);

export const BrushIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <path d="M12.5 2.5l1 1-6.2 6.2a2.5 2.5 0 0 1-3.3 3.3c.6-1 .6-2.2 1.8-3.3z" />
  </Svg>
);

export const OrbitIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <circle cx="8" cy="8" r="2.2" />
    <ellipse cx="8" cy="8" rx="6.2" ry="2.7" transform="rotate(-24 8 8)" />
  </Svg>
);

export const InboxIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <path d="M2.5 8.5L4.2 3.2h7.6l1.7 5.3v4.2a1 1 0 0 1-1 1h-9a1 1 0 0 1-1-1z" />
    <path d="M2.5 8.5h3.2l1 1.6h2.6l1-1.6h3.2" />
  </Svg>
);

export const ShieldIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <path d="M8 2l5 2v4c0 3.2-2.1 5.2-5 6.2C5.1 13.2 3 11.2 3 8V4z" />
  </Svg>
);

export const AlertIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <path d="M8 2.2L14 13H2z" />
    <line x1="8" y1="6.2" x2="8" y2="9.4" />
    <circle cx="8" cy="11.3" r="0.6" fill="currentColor" stroke="none" />
  </Svg>
);

export const CloseIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <line x1="3.5" y1="3.5" x2="12.5" y2="12.5" />
    <line x1="12.5" y1="3.5" x2="3.5" y2="12.5" />
  </Svg>
);

export const CubeIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <polygon points="8,1.8 13.5,5 13.5,11 8,14.2 2.5,11 2.5,5" />
    <polyline points="2.5,5 8,8.2 13.5,5" />
    <line x1="8" y1="8.2" x2="8" y2="14.2" />
  </Svg>
);

export const MusicNoteIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <path d="M6.5 11.8V4l6-1.2V10.5" />
    <circle cx="4.8" cy="12" r="1.8" />
    <circle cx="10.8" cy="10.8" r="1.8" />
  </Svg>
);

export const FilmIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <rect x="2" y="3" width="12" height="10" rx="1.4" />
    <line x1="5" y1="3" x2="5" y2="13" />
    <line x1="11" y1="3" x2="11" y2="13" />
  </Svg>
);

export const SparkIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <path d="M8 1.5l1.6 4.9L14.5 8l-4.9 1.6L8 14.5l-1.6-4.9L1.5 8l4.9-1.6z" />
  </Svg>
);

export const SunIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <circle cx="8" cy="8" r="2.8" />
    <path d="M8 1.8v1.5M8 12.7v1.5M1.8 8h1.5M12.7 8h1.5M3.6 3.6l1.1 1.1M11.3 11.3l1.1 1.1M12.4 3.6l-1.1 1.1M4.7 11.3l-1.1 1.1" />
  </Svg>
);

export const MoonIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <path d="M12.8 9.8A5.2 5.2 0 0 1 6.2 3.2a5.4 5.4 0 1 0 6.6 6.6z" />
  </Svg>
);

export const SearchIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <circle cx="7.2" cy="7.2" r="4.5" />
    <line x1="10.6" y1="10.6" x2="13.8" y2="13.8" />
  </Svg>
);

export const ZenIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <polyline points="2.5,5.8 2.5,2.5 5.8,2.5" />
    <polyline points="10.2,2.5 13.5,2.5 13.5,5.8" />
    <polyline points="13.5,10.2 13.5,13.5 10.2,13.5" />
    <polyline points="5.8,13.5 2.5,13.5 2.5,10.2" />
  </Svg>
);

export const HelpIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <circle cx="8" cy="8" r="6" />
    <path d="M6.2 6.2a1.8 1.8 0 1 1 2.7 1.6c-.7.4-.9.8-.9 1.5" />
    <circle cx="8" cy="11.5" r="0.6" fill="currentColor" stroke="none" />
  </Svg>
);

export const ChevronDownIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <polyline points="4,6 8,10 12,6" />
  </Svg>
);

export const ChevronRightIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <polyline points="6,4 10,8 6,12" />
  </Svg>
);

export const SafeFrameIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <rect x="2" y="2.5" width="12" height="11" rx="1.2" />
    <rect x="4.5" y="4.8" width="7" height="6.4" rx="0.6" strokeDasharray="1.6 1.4" />
  </Svg>
);

export const SendIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <path d="M13.8 2.4L7.4 8.8" />
    <polygon points="13.8,2.4 9.5,13.6 7.4,8.8 2.4,6.5" />
  </Svg>
);

export const PanelRightIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <rect x="2" y="2.5" width="12" height="11" rx="1.5" />
    <line x1="10" y1="2.5" x2="10" y2="13.5" />
  </Svg>
);

export const PanelBottomIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <rect x="2" y="2.5" width="12" height="11" rx="1.5" />
    <line x1="2" y1="10" x2="14" y2="10" />
  </Svg>
);

export const PanelLeftIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <rect x="2" y="2.5" width="12" height="11" rx="1.5" />
    <line x1="6" y1="2.5" x2="6" y2="13.5" />
  </Svg>
);

export const HandIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <path d="M5.5 8V3.8a.9.9 0 0 1 1.8 0V7M7.3 6.8V3a.9.9 0 0 1 1.8 0v3.8M9.1 7V4a.9.9 0 0 1 1.8 0v4.2M10.9 8.2V6a.9.9 0 0 1 1.8 0v3.8c0 2.4-1.7 4-4 4h-1c-1.8 0-3-1-3.7-2.6L2.7 8.4a.9.9 0 0 1 1.5-.9L5.5 9" />
  </Svg>
);

export const GizmoIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <rect x="3.5" y="3.5" width="9" height="9" strokeDasharray="2 1.5" />
    <rect x="2" y="2" width="2.5" height="2.5" fill="currentColor" stroke="none" />
    <rect x="11.5" y="2" width="2.5" height="2.5" fill="currentColor" stroke="none" />
    <rect x="2" y="11.5" width="2.5" height="2.5" fill="currentColor" stroke="none" />
    <rect x="11.5" y="11.5" width="2.5" height="2.5" fill="currentColor" stroke="none" />
  </Svg>
);

export const CopyIcon: React.FC<IconProps> = (p) => (
  <Svg {...p}>
    <rect x="5.5" y="5.5" width="8" height="8" rx="1.2" />
    <path d="M3.5 10.5H3a1.2 1.2 0 0 1-1.2-1.2V3A1.2 1.2 0 0 1 3 1.8h6.3A1.2 1.2 0 0 1 10.5 3v.5" />
  </Svg>
);
