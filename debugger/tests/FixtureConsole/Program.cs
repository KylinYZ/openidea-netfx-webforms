using System;

namespace FixtureConsole
{
    public static class Program
    {
        public static int Main(string[] args)
        {
            if (args.Length > 0 && args[0] == "collections") return PartBFixture.Run();
            string greeting = "Hello Console";
            int count = 42;
            Console.WriteLine(greeting + count);
            if (args.Length > 0 && args[0] == "exception")
            {
                try { throw new InvalidOperationException("Fixture exception"); }
                catch (InvalidOperationException) { Console.WriteLine("Handled"); }
            }
            if (args.Length > 0 && args[0] == "wait") System.Threading.Thread.Sleep(3000);
            if (args.Length > 0 && args[0] == "unhandled") throw new InvalidOperationException("Fixture unhandled exception");
            if (args.Length > 0 && args[0] == "framework-caught")
            {
                try { typeof(Program).GetMethod("ThrowForReflection").Invoke(null, null); }
                catch (System.Reflection.TargetInvocationException) { Console.WriteLine("Framework caught"); }
            }
            return 7;
        }
        public static void ThrowForReflection() { throw new InvalidOperationException("Fixture framework-caught exception"); }
    }
}
