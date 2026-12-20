using System;
using System.IO;
using System.Threading.Tasks;
using Firem;

internal static class ReviewSessionTests {
    static void Denied(Action attempt) {
        try {attempt();} catch(InvalidOperationException) {return;}
        throw new Exception("Approval was unexpectedly permitted");
    }
    public static void Verify() {
        int calls=0;
        var review=new ReviewSession<object>(approve=>{calls++;throw new IOException("Reply lost");},true);
        Denied(()=>review.Submit(true));
        try {review.Submit(true,true);} catch(IOException) {}
        Denied(()=>review.Submit(true,true));
        Denied(()=>review.Submit(false));
        var changed=new ReviewSession<object>(approve=>{calls++;return Task.FromResult(new object());});
        changed.Invalidate();
        Denied(()=>changed.Submit(true));
        if(calls!=1) throw new Exception("Invalid number of writes");
        Console.WriteLine("Source consent, lost response, invalidation and replay denial passed");
    }
}
