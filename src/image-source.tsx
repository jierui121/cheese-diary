import { useEffect, useState } from 'react';
import type { MouseEventHandler } from 'react';
import { api } from './api';

const imageSrcCache = new Map<string, string>();
const imageSrcPending = new Map<string, Promise<string>>();

export interface ImageSourceState {
  src: string | null;
  loading: boolean;
  failed: boolean;
}

function cacheKey(path: string, thumbnail: boolean): string {
  return `${thumbnail ? 'thumbnail' : 'full'}:${path}`;
}

async function loadImageSrc(path: string, thumbnail: boolean): Promise<string> {
  if (typeof window === 'undefined' || !(window as Window & { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__) {
    throw new Error('Tauri runtime unavailable');
  }
  const key = cacheKey(path, thumbnail);
  const cached = imageSrcCache.get(key);
  if (cached) return cached;
  const pending = imageSrcPending.get(key);
  if (pending) return pending;

  const request = thumbnail ? api.readImageThumbnailDataUrl(path) : api.readImageDataUrl(path);
  const task = request
    .then((src) => {
      imageSrcCache.set(key, src);
      imageSrcPending.delete(key);
      return src;
    })
    .catch((error) => {
      imageSrcPending.delete(key);
      throw error;
    });
  imageSrcPending.set(key, task);
  return task;
}

export function useImageSource(path: string, thumbnail = false): ImageSourceState {
  const key = cacheKey(path, thumbnail);
  const cached = imageSrcCache.get(key) ?? null;
  const [state, setState] = useState(() => ({
    key,
    src: cached,
    loading: Boolean(path.trim()) && !cached,
    failed: false,
  }));

  const current = state.key === key
    ? state
    : {
      key,
      src: cached,
      loading: Boolean(path.trim()) && !cached,
      failed: false,
    };

  useEffect(() => {
    if (!path.trim()) {
      setState({ key, src: null, loading: false, failed: false });
      return;
    }
    const cached = imageSrcCache.get(key);
    if (cached) {
      setState({ key, src: cached, loading: false, failed: false });
      return;
    }
    let active = true;
    setState({ key, src: null, loading: true, failed: false });
    void loadImageSrc(path, thumbnail)
      .then((value) => {
        if (active) setState({ key, src: value, loading: false, failed: false });
      })
      .catch(() => {
        if (active) setState({ key, src: null, loading: false, failed: true });
      });
    return () => {
      active = false;
    };
  }, [key, path, thumbnail]);

  return current;
}

interface LocalImageProps {
  path: string;
  alt: string;
  className?: string;
  loading?: 'lazy' | 'eager';
  draggable?: boolean;
  thumbnail?: boolean;
  onClick?: MouseEventHandler<HTMLSpanElement>;
}

export function LocalImage(props: LocalImageProps) {
  const { src, loading, failed } = useImageSource(props.path, props.thumbnail);
  return (
    <span className={`local-image${props.className ? ` ${props.className}` : ''}`} onClick={props.onClick}>
      {src ? (
        <img
          src={src}
          alt={props.alt}
          loading={props.loading}
          draggable={props.draggable}
        />
      ) : null}
      {loading ? (
        <span className="image-loading" role="status">
          <span className="image-loading-spinner" aria-hidden="true" />
          <span>加载中</span>
        </span>
      ) : null}
      {failed ? <span className="image-load-failed">图片无法加载</span> : null}
    </span>
  );
}
