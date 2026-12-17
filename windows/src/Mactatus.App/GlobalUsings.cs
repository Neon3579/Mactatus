// WPF 프로젝트는 System.IO를 자동으로 넣지 않는다(System.Windows.Shapes.Path와 이름이 겹쳐서).
// 이 프로젝트는 Shapes를 쓰지 않으므로 System.IO를 전역으로 쓴다.
global using System.IO;
