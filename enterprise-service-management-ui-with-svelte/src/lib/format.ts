export const words = (code: string): string => {
  const text = code.replaceAll("_", " ");
  return text.charAt(0).toUpperCase() + text.slice(1);
};

export function duration(seconds: number | null | undefined): string {
  if (seconds === null || seconds === undefined) return "Not yet known";
  if (seconds < 60) return `${Math.round(seconds)} s`;
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `${minutes} min`;
  if (minutes < 1440)
    return `${Math.floor(minutes / 60)} h ${minutes % 60} min`;
  return `${Math.floor(minutes / 1440)} d ${Math.floor((minutes % 1440) / 60)} h`;
}

const dateTimeFormat = new Intl.DateTimeFormat("en-GB", {
  dateStyle: "medium",
  timeStyle: "short",
});

export function dateTime(value: string | number | null | undefined): string {
  if (value === null || value === undefined || value === "") return "None";
  const date = new Date(value);
  return Number.isNaN(date.getTime())
    ? String(value)
    : dateTimeFormat.format(date);
}
