export class VmotionError extends Error {
  constructor(
    public code: string,
    message: string,
    public details: unknown = undefined,
  ) {
    super(message);
    this.name = 'VmotionError';
  }
}
