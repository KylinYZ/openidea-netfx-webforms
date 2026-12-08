using System;

namespace FixtureConsole
{
    public static class Program
    {
        public static int Main(string[] args)
        {
            string greeting = "Hello Console";
            int count = 42;
            Console.WriteLine(greeting + count);
            if (args.Length > 0 && args[0] == "exception")
            {
                try { throw new InvalidOperationException("Fixture exception"); }
                catch (InvalidOperationException) { Console.WriteLine("Handled"); }
            }
            if (args.Length > 0 && args[0] == "wait") System.Threading.Thread.Sleep(3000);
            return 7;
        }
    }
}
