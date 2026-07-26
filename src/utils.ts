export function localDateString(date = new Date()): string {
  const year = date.getFullYear();
  const month = `${date.getMonth() + 1}`.padStart(2, '0');
  const day = `${date.getDate()}`.padStart(2, '0');
  return `${year}-${month}-${day}`;
}

export function defaultFuzzyTime(date = new Date()): string {
  const hour = date.getHours();
  if (hour >= 5 && hour < 11) return '上午';
  if (hour >= 11 && hour < 14) return '中午';
  if (hour >= 14 && hour < 18) return '下午';
  if (hour >= 18 && hour < 23) return '晚上';
  return '凌晨';
}

export function captureStatusLabel(status: string): string {
  const labels: Record<string, string> = {
    queued: '排队中',
    pending_config: '待配置模型',
    analyzing: '识别中',
    done: '已生成',
    failed: '失败',
  };
  return labels[status] ?? status;
}

export function confidenceLabel(value?: number | null): string {
  if (value === undefined || value === null) return '未标注';
  return `${Math.round(value * 100)}%`;
}
