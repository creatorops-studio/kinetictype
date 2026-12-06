// Hand-written Remotion equivalent of the title-card template.
// This is the "old way" an AI agent would produce without
// kinetictype: a React + Remotion component, a composition
// registration, and a render command. Token count of this file
// (chars / 4) is the denominator of the token-saving benchmark.
import React from 'react';
import {
  AbsoluteFill,
  Composition,
  interpolate,
  spring,
  useCurrentFrame,
  useVideoConfig,
} from 'remotion';

const Title: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();

  const titleOpacity = interpolate(frame, [0, 9], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
  const subtitleY = interpolate(frame, [18, 27], [40, 0], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
  const subtitleOpacity = interpolate(frame, [18, 27], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
  const scale = spring({ frame, fps, config: { damping: 100 } });

  return (
    <AbsoluteFill
      style={{ backgroundColor: '#0B0B0F', justifyContent: 'center' }}
    >
      <div
        style={{
          opacity: titleOpacity,
          transform: `scale(${scale})`,
          fontFamily: 'Lato, sans-serif',
          fontWeight: 900,
          fontSize: 120,
          color: '#FFFFFF',
          textAlign: 'center',
        }}
      >
        KINETIC
      </div>
      <div
        style={{
          opacity: subtitleOpacity,
          transform: `translateY(${subtitleY}px)`,
          fontFamily: 'Lato, sans-serif',
          fontSize: 56,
          color: '#FFD166',
          textAlign: 'center',
          marginTop: 24,
        }}
      >
        type in motion
      </div>
    </AbsoluteFill>
  );
};

export const RemotionRoot: React.FC = () => {
  return (
    <Composition
      id="TitleCard"
      component={Title}
      durationInFrames={90}
      fps={30}
      width={720}
      height={1280}
    />
  );
};

// Render with:
//   npx remotion render TitleCard out.mp4
// Requires Node.js, the Remotion CLI, and a headless Chrome
// (~500 MB+) to render. kinetictype does the same job from one
// JSON spec with one offline binary.
