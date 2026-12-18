import { useState } from "react";
import { Button } from "@/ui/button";
import { Dialog } from "@/ui/dialog";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/ui/tabs";
import { Toaster, toast } from "@/ui/toaster";

// A throwaway page that proves these parts run under the CSP. The shell replaces it.
export default function App() {
  const [open, setOpen] = useState(false);
  return (
    <main className="p-4">
      <Button onClick={() => setOpen(true)}>Open dialog</Button>
      <Dialog
        open={open}
        onOpenChange={setOpen}
        title="Spike dialog"
        description="Runs under the CSP."
      />
      <Tabs defaultValue="one" className="mt-4">
        <TabsList>
          <TabsTrigger value="one">One</TabsTrigger>
          <TabsTrigger value="two">Two</TabsTrigger>
        </TabsList>
        <TabsContent value="one">First panel</TabsContent>
        <TabsContent value="two">Second panel</TabsContent>
      </Tabs>
      <Button variant="outline" className="mt-4" onClick={() => toast("Spike toast")}>
        Fire toast
      </Button>
      <Toaster />
    </main>
  );
}
