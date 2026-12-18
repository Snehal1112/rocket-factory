import { Alert, AlertDescription } from "@/ui/alert";
import { Button } from "@/ui/button";

// The error banner: the code text of a failed call and a Dismiss button. Hidden without an error.
export function ErrorBanner({ error, onDismiss }: { error: string | null; onDismiss: () => void }) {
  if (!error) return null;
  return (
    <Alert variant="destructive" className="mt-4">
      <AlertDescription>{error}</AlertDescription>
      <Button type="button" variant="outline" size="sm" onClick={onDismiss}>
        Dismiss
      </Button>
    </Alert>
  );
}
